use super::{Failure, Result, abi, configuration};
use siglus_scene_vm::render::Renderer;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) struct Published {
    pub pixels: Arc<Vec<u8>>,
    pub identity: abi::FrameIdentity,
    pub info: abi::SurfaceInfo,
    pub timestamp: u64,
}
impl Published {
    pub fn surface(&self, after: abi::FrameIdentity) -> abi::FrameSurface {
        abi::FrameSurface::snapshot(after, self.identity, self.info, self.timestamp, || {
            Some(abi::CpuLease::share(&self.pixels, Vec::as_slice))
        })
    }
}
pub(super) fn empty_lease() -> abi::CpuLease {
    abi::CpuLease::empty()
}
pub(super) struct Readback {
    slots: [Option<Arc<Vec<u8>>>; 3],
    reserved: Option<usize>,
    deadline: Option<Instant>,
    pub generation: u64,
}
impl Readback {
    pub fn new() -> Self {
        Self {
            slots: Default::default(),
            reserved: None,
            deadline: None,
            generation: 0,
        }
    }
    fn writable_index(&self) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.as_ref().is_none_or(|p| Arc::strong_count(p) == 1))
    }
    pub fn cancel(&mut self, renderer: &mut Renderer) {
        renderer.cancel_frame_readback();
        self.reserved = None;
        self.deadline = None;
    }
    pub fn poll(
        &mut self,
        renderer: &mut Renderer,
        epoch: u64,
        logical: (u32, u32),
        timestamp: u64,
    ) -> Result<Option<Published>> {
        if self
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.cancel(renderer);
            return Err(Failure::new(
                abi::CORE_ERROR,
                "SHINKI_EMU_SIGLUS_READBACK_TIMEOUT",
                "native frame readback exceeded five seconds",
            ));
        }
        if self.reserved.is_none() && renderer.hosted_frame_generation() == self.generation {
            return Ok(None);
        }
        let index = if let Some(index) = self.reserved {
            index
        } else {
            let Some(index) = self.writable_index() else {
                return Ok(None);
            };
            self.reserved = Some(index);
            self.deadline = Some(Instant::now() + Duration::from_secs(5));
            index
        };
        let slot = self.slots[index].get_or_insert_with(|| Arc::new(Vec::new()));
        let pixels = Arc::get_mut(slot).expect("reserved pixels have no consumer");
        let completed = renderer.poll_frame_rgba(pixels).map_err(Failure::native)?;
        let Some((width, height, generation)) = completed else {
            return Ok(None);
        };
        let info = configuration::surface(width, height, logical)?;
        if pixels.len() != info.cpu_bytes()? {
            return Err(abi::CORE_ERROR.into());
        }
        self.reserved = None;
        self.deadline = None;
        self.generation = generation;
        Ok(Some(Published {
            pixels: Arc::clone(slot),
            identity: abi::FrameIdentity {
                session_epoch: epoch,
                output_epoch: 1,
                generation,
            },
            info,
            timestamp,
        }))
    }
}

#[test]
fn repeat_borrows_do_not_consume_readback_slots() {
    let mut pool = Readback::new();
    let mut held = Vec::new();
    for generation in 1..=3u64 {
        let slot = pool.writable_index().unwrap();
        assert_eq!(slot, generation as usize - 1);
        let pixels = pool.slots[slot].insert(Arc::new(vec![generation as u8; 4]));
        let frame = Published {
            pixels: pixels.clone(),
            identity: abi::FrameIdentity {
                session_epoch: 9,
                output_epoch: 1,
                generation,
            },
            info: configuration::surface(1, 1, (1, 1)).ok().unwrap(),
            timestamp: generation,
        };
        assert_eq!(frame.surface(frame.identity).state, abi::FRAME_UNCHANGED);
        for _ in 0..4 {
            let raw = frame.surface(Default::default());
            // SAFETY: the independent lease is immediately transferred to its owner.
            held.push(unsafe { abi::CpuFrame::adopt(raw, 9) }.unwrap());
        }
    }
    assert!(pool.writable_index().is_none());
    held.truncate(9);
    assert!(pool.writable_index().is_none());
    held.truncate(8);
    assert_eq!(pool.writable_index(), Some(2));
    drop(pool);
    assert_eq!(held[0].identity().generation, 1);
    drop(held);
}
