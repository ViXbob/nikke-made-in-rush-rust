//! Object annotations use the same names, bounds and track IDs in live play and replay.
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::Result;

use crate::{recording, tracking::Tracker, vision::kind};

pub(super) fn create(path: &Path, header: &str) -> Result<BufWriter<File>> {
    let mut out = BufWriter::new(recording::create_output(path)?);
    writeln!(out, "{header}")?;
    Ok(out)
}

pub(super) fn objects(path: &Path) -> Result<BufWriter<File>> {
    create(
        path,
        "frame,capture_us,track_id,kind,left,top,right,bottom,confidence,vx_px_s,vy_px_s",
    )
}

pub(super) fn write_objects(
    out: &mut impl Write,
    index: usize,
    capture_us: u64,
    tracker: &Tracker,
) -> Result<()> {
    for t in &tracker.tracks {
        let m = t.mark;
        write!(
            out,
            "{index},{capture_us},{},{},{},{},{},{},{},",
            t.id,
            kind::name(m.kind),
            m.left,
            m.top,
            m.right,
            m.bottom,
            m.quality
        )?;
        match t.velocity {
            Some((vx, vy)) => writeln!(out, "{vx},{vy}")?,
            None => writeln!(out, ",")?,
        }
    }
    Ok(())
}
