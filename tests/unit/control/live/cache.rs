//! Disposable cache for the expensive archive -> normalized CUDA scene step.
//! Focus, recorded actions, expectations and controller state always stay outside.
use crate::vision::{Edge, Mark, Scene};
use anyhow::{Result, ensure};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    path::{Path, PathBuf},
    sync::LazyLock,
};

#[path = "cache_tests.rs"]
mod tests;

fn fingerprint(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

// Controller-only edits leave this identity unchanged. The compiled PTX
// covers the device kernels and included CUDA headers.
static PIPELINE: LazyLock<u64> = LazyLock::new(|| {
    let inputs: &[&[u8]] = &[
        include_bytes!(concat!(env!("OUT_DIR"), "/terrain.ptx")),
        include_bytes!("../../../../native/interop.cpp"),
        include_bytes!("../../../../kernels/terrain.h"),
        include_bytes!("../../../../src/vision.rs"),
        include_bytes!("../../../../src/vision/batch.rs"),
        include_bytes!("../../../../src/session/batch.rs"),
        include_bytes!("../../../../src/recording.rs"),
        include_bytes!("../../../../src/recording/delta.rs"),
        include_bytes!("../../../../build.rs"),
        include_bytes!("../../../../Cargo.lock"),
        include_bytes!("cache.rs"),
    ];
    fingerprint(inputs)
});

fn identity(archive: &Path) -> Result<u64> {
    let meta = archive.metadata()?;
    Ok(fingerprint((
        *PIPELINE,
        archive,
        meta.len(),
        meta.modified()?,
        meta.created().ok(),
    )))
}

pub(super) struct Cache {
    path: PathBuf,
    key: u64,
    bytes: usize,
}

impl Cache {
    pub(super) fn new(
        archive: &Path,
        session: usize,
        run: usize,
        frames: usize,
        objects: usize,
    ) -> Result<Self> {
        Ok(Self {
            path: PathBuf::from(format!(
                "recordings/.cache/live-scenes/live-{session:02}-run-{run:02}.zst"
            )),
            key: identity(archive)?,
            // Two u64 clocks, one count, fourteen i32 scene fields and
            // six i32 fields per measured object. No fixed-size unused slots.
            bytes: frames * (16 + 15 * 4) + objects * 6 * 4,
        })
    }

    pub(super) fn load(&self) -> Option<Vec<u8>> {
        let max = zstd::zstd_safe::compress_bound(self.bytes) + 8;
        if fs::metadata(&self.path).ok()?.len() > max as u64 {
            return None;
        }
        let raw = fs::read(&self.path).ok()?;
        let (tag, payload) = raw.split_first_chunk::<8>()?;
        // Bind the checksum to this archive and detector. Corrupt, stale
        // or incomplete files are misses, never a partial replay.
        if u64::from_le_bytes(*tag) != fingerprint((self.key, payload)) {
            return None;
        }
        let data = zstd::bulk::decompress(payload, self.bytes).ok()?;
        (data.len() == self.bytes).then_some(data)
    }

    pub(super) fn store(&self, data: &[u8]) -> Result<()> {
        ensure!(data.len() == self.bytes, "invalid scene cache length");
        let payload = zstd::bulk::compress(data, 1)?;
        let tag = fingerprint((self.key, payload.as_slice())).to_le_bytes();
        fs::create_dir_all(self.path.parent().unwrap())?;
        let temp = self
            .path
            .with_extension(format!("{}.tmp", std::process::id()));
        let mut f = fs::File::create_new(&temp)?;
        let result = (|| -> std::io::Result<()> {
            f.write_all(&tag)?;
            f.write_all(&payload)?;
            drop(f);
            fs::rename(&temp, &self.path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        Ok(result?)
    }

    pub(super) fn check_source(&self, archive: &Path) -> Result<()> {
        ensure!(
            self.key == identity(archive)?,
            "archive changed during replay"
        );
        Ok(())
    }
}

pub(super) fn encode(dst: &mut Vec<u8>, capture: u64, observed: u64, s: &Scene) {
    dst.extend(capture.to_le_bytes());
    dst.extend(observed.to_le_bytes());
    dst.extend((s.objects().len() as u32).to_le_bytes());
    for m in s.objects() {
        for n in [m.kind, m.left, m.top, m.right, m.bottom, m.quality] {
            dst.extend(n.to_le_bytes());
        }
    }
    for n in [
        s.edge.left,
        s.edge.right,
        s.edge.y,
        s.edge.support,
        s.hp,
        s.rush,
        s.fragments,
        s.metres,
        s.gold,
        s.silver,
        s.total_score,
        s.training_restart,
        s.menu,
        s.overflow,
    ] {
        dst.extend(n.to_le_bytes());
    }
}

pub(super) fn decode(src: &mut &[u8]) -> Option<(u64, u64, Scene)> {
    fn take<const N: usize>(src: &mut &[u8]) -> Option<[u8; N]> {
        let (field, rest) = src.split_first_chunk()?;
        *src = rest;
        Some(*field)
    }
    let capture = u64::from_le_bytes(take(src)?);
    let observed = u64::from_le_bytes(take(src)?);
    let count = u32::from_le_bytes(take(src)?) as usize;
    let mut next = || take(src).map(i32::from_le_bytes);
    let mut objects = [Mark::default(); 128];
    let marks = objects.get_mut(..count)?;
    for m in marks.iter_mut() {
        *m = Mark {
            kind: next()?,
            left: next()?,
            top: next()?,
            right: next()?,
            bottom: next()?,
            quality: next()?,
        };
    }
    let mut s = Scene::fixture(marks);
    s.edge = Edge {
        left: next()?,
        right: next()?,
        y: next()?,
        support: next()?,
    };
    s.hp = next()?;
    s.rush = next()?;
    s.fragments = next()?;
    s.metres = next()?;
    s.gold = next()?;
    s.silver = next()?;
    s.total_score = next()?;
    s.training_restart = next()?;
    s.menu = next()?;
    s.overflow = next()?;
    Some((capture, observed, s))
}
