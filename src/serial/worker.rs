//! Background serial worker: owns the port handle on a dedicated thread.

use std::io::{Read, Write};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{unbounded, Receiver, RecvTimeoutError, Sender, TryRecvError};

use crate::serial::config::SerialConfig;

#[derive(Debug)]
pub enum WorkerCmd {
    Open(SerialConfig),
    Close,
    Write(Vec<u8>),
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum WorkerEvent {
    Opened,
    Closed,
    Data(Vec<u8>),
    Written,
    Error(String),
}

pub struct SerialWorker {
    cmd_tx: Option<Sender<WorkerCmd>>,
    event_rx: Receiver<WorkerEvent>,
    _event_tx: Sender<WorkerEvent>,
    join: Option<JoinHandle<()>>,
}

impl Default for SerialWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl SerialWorker {
    pub fn new() -> Self {
        let (event_tx, event_rx) = unbounded();
        Self {
            cmd_tx: None,
            event_rx,
            _event_tx: event_tx,
            join: None,
        }
    }

    pub fn list_ports() -> Vec<String> {
        match serialport::available_ports() {
            Ok(ports) => {
                let mut names: Vec<String> = ports.into_iter().map(|p| p.port_name).collect();
                names.sort();
                names
            }
            Err(_) => Vec::new(),
        }
    }

    pub fn start(&mut self) {
        if self.cmd_tx.is_some() {
            return;
        }

        let (cmd_tx, cmd_rx) = unbounded::<WorkerCmd>();
        let event_tx = self._event_tx.clone();

        let join = thread::Builder::new()
            .name("serial-worker".into())
            .spawn(move || worker_loop(cmd_rx, event_tx))
            .expect("failed to spawn serial worker");

        self.cmd_tx = Some(cmd_tx);
        self.join = Some(join);
    }

    pub fn open(&self, config: SerialConfig) {
        self.send(WorkerCmd::Open(config));
    }

    pub fn close(&self) {
        self.send(WorkerCmd::Close);
    }

    pub fn write(&self, data: Vec<u8>) {
        self.send(WorkerCmd::Write(data));
    }

    pub fn poll_events(&self) -> Vec<WorkerEvent> {
        let mut events = Vec::new();
        loop {
            match self.event_rx.try_recv() {
                Ok(ev) => events.push(ev),
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        events
    }

    fn send(&self, cmd: WorkerCmd) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(cmd);
        }
    }
}

impl Drop for SerialWorker {
    fn drop(&mut self) {
        self.send(WorkerCmd::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Handle one worker command. Returns `false` when the worker thread should exit.
fn apply_cmd(
    cmd: WorkerCmd,
    port: &mut Option<Box<dyn serialport::SerialPort>>,
    event_tx: &Sender<WorkerEvent>,
) -> bool {
    match cmd {
        WorkerCmd::Shutdown => {
            drop(port.take());
            let _ = event_tx.send(WorkerEvent::Closed);
            false
        }
        WorkerCmd::Close => {
            port.take();
            let _ = event_tx.send(WorkerEvent::Closed);
            true
        }
        WorkerCmd::Open(config) => {
            port.take();
            match config.open_port() {
                Ok(p) => {
                    *port = Some(p);
                    let _ = event_tx.send(WorkerEvent::Opened);
                }
                Err(err) => {
                    let _ = event_tx.send(WorkerEvent::Error(format!("Open failed: {err}")));
                }
            }
            true
        }
        WorkerCmd::Write(data) => {
            if let Some(p) = port.as_mut() {
                match p.write_all(&data).and_then(|_| p.flush()) {
                    Ok(()) => {
                        let _ = event_tx.send(WorkerEvent::Written);
                    }
                    Err(err) => {
                        let _ = event_tx.send(WorkerEvent::Error(format!("Write failed: {err}")));
                    }
                }
            } else {
                let _ = event_tx.send(WorkerEvent::Error("Not connected".into()));
            }
            true
        }
    }
}

fn worker_loop(cmd_rx: Receiver<WorkerCmd>, event_tx: Sender<WorkerEvent>) {
    let mut port: Option<Box<dyn serialport::SerialPort>> = None;
    let mut buf = [0u8; 4096];

    loop {
        match cmd_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(cmd) => {
                if !apply_cmd(cmd, &mut port, &event_tx) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        while let Ok(cmd) = cmd_rx.try_recv() {
            if !apply_cmd(cmd, &mut port, &event_tx) {
                return;
            }
        }

        if let Some(p) = port.as_mut() {
            let available = p.bytes_to_read().unwrap_or(0);
            if available == 0 {
                continue;
            }
            let to_read = buf.len().min(available as usize);
            match p.read(&mut buf[..to_read]) {
                Ok(0) => {}
                Ok(n) => {
                    let _ = event_tx.send(WorkerEvent::Data(buf[..n].to_vec()));
                }
                Err(err) if err.kind() == std::io::ErrorKind::TimedOut => {}
                Err(err) => {
                    let _ = event_tx.send(WorkerEvent::Error(format!("Read failed: {err}")));
                    port.take();
                    let _ = event_tx.send(WorkerEvent::Closed);
                }
            }
        }
    }
}