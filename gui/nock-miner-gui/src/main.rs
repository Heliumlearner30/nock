use std::process::Stdio;
use std::time::Duration;

use eframe::egui::{self, Align, Button, Color32, Layout, RichText, TextEdit, Ui, Vec2, ScrollArea};
use eframe::{App, Frame, NativeOptions};
use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::runtime::Runtime;
use tokio::sync::mpsc;
use tokio::time::sleep;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct MinerConfig {
    mining_pubkey: String,
    advanced_specs: Vec<String>,
    threads: u64,
    fakenet: bool,
    grpc_address: String,
    bind: String,
}

enum MinerControl {
    Start(MinerConfig),
    Stop,
}

#[derive(Debug, Clone, Default)]
struct MinerState {
    running: bool,
    last_output: String,
    error: Option<String>,
}

struct MinerGui {
    rt: Runtime,
    tx: mpsc::Sender<MinerControl>,
    state: MinerState,
    cfg: MinerConfig,
}

impl MinerGui {
    fn new() -> Self {
        let rt = Runtime::new().expect("tokio runtime");
        let (tx, mut rx) = mpsc::channel::<MinerControl>(4);
        let (state_tx, mut state_rx) = mpsc::channel::<MinerState>(8);

        // background controller
        rt.spawn(async move {
            let mut child: Option<tokio::process::Child> = None;
            let mut state = MinerState::default();

            loop {
                tokio::select! {
                    biased;
                    Some(cmd) = rx.recv() => {
                        match cmd {
                            MinerControl::Start(cfg) => {
                                if child.is_some() { continue; }
                                let mut args: Vec<String> = vec![];
                                if cfg.fakenet { args.push("--fakenet".into()); }
                                if !cfg.grpc_address.is_empty() {
                                    args.push("--grpc-address".into());
                                    args.push(cfg.grpc_address.clone());
                                }
                                if !cfg.bind.is_empty() {
                                    args.push("--bind".into());
                                    args.push(cfg.bind.clone());
                                }
                                if !cfg.mining_pubkey.is_empty() {
                                    args.push("--mining-pubkey".into());
                                    args.push(cfg.mining_pubkey.clone());
                                }
                                for adv in cfg.advanced_specs.iter() {
                                    args.push("--mining-key-adv".into());
                                    args.push(adv.clone());
                                }
                                if cfg.threads > 0 { args.push("--num-threads".into()); args.push(cfg.threads.to_string()); }

                                // Spawn nockchain
                                let mut cmd = Command::new("nockchain");
                                cmd.args(args)
                                    .stdout(Stdio::piped())
                                    .stderr(Stdio::piped());
                                match cmd.spawn() {
                                    Ok(mut c) => {
                                        let mut out = c.stdout.take();
                                        let mut err = c.stderr.take();
                                        state.running = true;
                                        let _ = state_tx.send(state.clone()).await;

                                        // Pipe stdout/stderr watching
                                        let state_tx_out = state_tx.clone();
                                        tokio::spawn(async move {
                                            use tokio::io::{AsyncBufReadExt, BufReader};
                                            if let Some(stdout) = out.take() {
                                                let mut reader = BufReader::new(stdout).lines();
                                                while let Ok(Some(line)) = reader.next_line().await {
                                                    let mut s = MinerState::default();
                                                    s.running = true;
                                                    s.last_output = line;
                                                    let _ = state_tx_out.send(s).await;
                                                }
                                            }
                                        });
                                        let state_tx_err = state_tx.clone();
                                        tokio::spawn(async move {
                                            use tokio::io::{AsyncBufReadExt, BufReader};
                                            if let Some(stderr) = err.take() {
                                                let mut reader = BufReader::new(stderr).lines();
                                                while let Ok(Some(line)) = reader.next_line().await {
                                                    let mut s = MinerState::default();
                                                    s.running = true;
                                                    s.last_output = format!("[err] {}", line);
                                                    let _ = state_tx_err.send(s).await;
                                                }
                                            }
                                        });

                                        child = Some(c);
                                    }
                                    Err(e) => {
                                        state.error = Some(format!("Failed to start nockchain: {}", e));
                                        state.running = false;
                                        let _ = state_tx.send(state.clone()).await;
                                    }
                                }
                            }
                            MinerControl::Stop => {
                                if let Some(mut c) = child.take() {
                                    if let Err(e) = c.kill().await { let _ = e; }
                                    state.running = false;
                                    let _ = state_tx.send(state.clone()).await;
                                }
                            }
                        }
                    }
                    Some(new_state) = state_rx.recv() => {
                        // ignore: there is no external state_rx
                        let _ = new_state;
                    }
                    else => { sleep(Duration::from_millis(50)).await; }
                }
            }
        });

        let mut cfg = MinerConfig::default();
        cfg.threads = (num_cpus::get().saturating_sub(2).max(1)) as u64;
        cfg.grpc_address = "http://127.0.0.1:5555".into();
        cfg.bind = "/ip4/0.0.0.0/udp/0/quic-v1".into();

        Self { rt, tx, state: MinerState::default(), cfg }
    }

    fn ui_controls(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Mining pubkey (Base58)");
            ui.add(TextEdit::singleline(&mut self.cfg.mining_pubkey).desired_width(300.0));
        });
        ui.horizontal(|ui| {
            ui.label("Advanced key specs (share,m:key1,key2), one per line");
        });
        ui.add(TextEdit::multiline(&mut self.cfg.advanced_specs.join("\n")).desired_rows(3));
        // The above creates a snapshot string; re-split each frame
        let adv = self.cfg.advanced_specs.join("\n");
        self.cfg.advanced_specs = adv
            .lines()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        ui.horizontal(|ui| {
            ui.label("Threads");
            let mut threads_str = self.cfg.threads.to_string();
            if ui.add(TextEdit::singleline(&mut threads_str).desired_width(80.0)).changed() {
                if let Ok(v) = threads_str.parse::<u64>() { self.cfg.threads = v.max(1); }
            }
            if ui.button("Auto").clicked() {
                self.cfg.threads = (num_cpus::get().saturating_sub(2).max(1)) as u64;
            }
        });

        ui.horizontal(|ui| {
            let mut fakenet = self.cfg.fakenet;
            if ui.checkbox(&mut fakenet, "Fakenet").changed() { self.cfg.fakenet = fakenet; }
            ui.separator();
            ui.label("gRPC address");
            ui.add(TextEdit::singleline(&mut self.cfg.grpc_address).desired_width(220.0));
            ui.separator();
            ui.label("Bind");
            ui.add(TextEdit::singleline(&mut self.cfg.bind).desired_width(260.0));
        });

        ui.separator();
        ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
            if ui.add_enabled(!self.state.running, Button::new("Start Mining")).clicked() {
                let _ = self.tx.try_send(MinerControl::Start(self.cfg.clone()));
                self.state.running = true;
            }
            if ui.add_enabled(self.state.running, Button::new("Stop")).clicked() {
                let _ = self.tx.try_send(MinerControl::Stop);
                self.state.running = false;
            }
        });

        ui.separator();
        ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
            let text = if self.state.last_output.is_empty() {
                "Waiting for miner output...".to_string()
            } else { self.state.last_output.clone() };
            ui.colored_label(Color32::LIGHT_GRAY, text);
            if let Some(err) = &self.state.error { ui.colored_label(Color32::RED, err); }
        });
    }
}

impl App for MinerGui {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut Frame) {
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.heading(RichText::new("Nock Miner").strong());
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            self.ui_controls(ui);
        });
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

fn main() -> eframe::Result<()> {
    // Native window options
    let mut options = NativeOptions::default();
    options.viewport = egui::ViewportBuilder::default().with_inner_size(Vec2::new(720.0, 520.0));

    eframe::run_native(
        "Nock Miner",
        options,
        Box::new(|_cc| Ok(Box::new(MinerGui::new()))),
    )
}
