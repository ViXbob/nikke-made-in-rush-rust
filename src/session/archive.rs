//! One bounded CPU encoder per full recording. Only this worker owns the
//! predictor, the Zstandard context and the output file.
use std::borrow::Borrow;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::mpsc::{self, SyncSender};
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result};

use super::KeyStats;
use crate::recording::{Packet, Recorder, create_output};

pub(super) struct Archive(JoinHandle<Result<()>>);

impl Archive {
    // Manual capture transfers ownership. Play shares the same packet with
    // the optional rolling clip history, without cloning the RGBA buffer.
    pub(super) fn start<T: Borrow<Packet> + Send + 'static>(
        path: PathBuf,
    ) -> Result<(SyncSender<T>, Self)> {
        let (tx, rx) = mpsc::sync_channel::<T>(6);
        let worker = thread::Builder::new()
            .name("rush-archive".into())
            .spawn(move || {
                let mut writer = None;
                let mut keys = KeyStats::default();
                let mut count = 0;
                for item in rx {
                    let packet = item.borrow();
                    let recorder = match &mut writer {
                        Some(recorder) => recorder,
                        None => writer.insert(Recorder::new(
                            BufWriter::new(create_output(&path)?),
                            packet.format,
                        )?),
                    };
                    recorder
                        .append(packet)
                        .with_context(|| format!("record frame {count}"))?;
                    keys.observe(&packet.sample);
                    count += 1;
                }
                if let Some(writer) = writer {
                    writer.finish()?;
                    println!("Saved {count} frames to {}", path.display());
                    if keys.focused > 0 || keys.presses + keys.releases > 0 {
                        keys.report(false);
                    }
                }
                Ok(())
            })?;
        Ok((tx, Self(worker)))
    }

    pub(super) fn finish(self) -> Result<()> {
        self.0
            .join()
            .map_err(|_| anyhow::anyhow!("recording worker panicked"))?
    }
}

#[cfg(test)]
#[path = "../../tests/unit/session/archive.rs"]
mod tests;
