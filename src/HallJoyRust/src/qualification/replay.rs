//! Deterministic USB script. An empty packet requests an orderly shutdown.
//! Deadlines use an isolated, virtual clock. No worker or physical handle.
use crate::vendor_hid::{Transport,Output};
use std::{io,time::Duration,cell::Cell,collections::VecDeque};

pub(crate) struct Replay {
    #[cfg(test)]
    pub(crate) protected:bool,
    pub(crate) staged: Option<(&'static str, Vec<(u16, u16)>)>,
    pub(crate) accept_map: bool,
    pub(crate) cancel_on_stage:bool,
    pub(crate) clock: Cell<Duration>,
    pub(crate) stop: bool,
    // Optional scripted silence or transport loss before the next reply.
    pub(crate) read_steps: VecDeque<io::Result<usize>>,
    pub(crate) writes: Vec<(Vec<u8>, Output)>,
    pub(crate) replies: VecDeque<Vec<u8>>,
    pub(crate) on_write: std::rc::Rc<dyn Fn(&mut Replay, &[u8], Output) -> io::Result<()>>,
}

impl Replay {
    pub(crate) fn new(on_write: impl Fn(&mut Replay, &[u8], Output) -> io::Result<()> + 'static) -> Self {
        Self {
            #[cfg(test)]
            protected:false,
            clock: Cell::new(Duration::ZERO),
            stop: false,
            staged: None,
            accept_map: false,
            cancel_on_stage:false,
            read_steps: VecDeque::new(),
            writes: vec![],
            replies: VecDeque::new(),
            on_write: std::rc::Rc::new(on_write),
        }
    }

}

impl Transport for Replay {
    #[cfg(test)]
    fn restore_pending(&mut self,active:bool)->io::Result<()>{
        self.protected=active;
        Ok(())
    }

    fn stage_layout(&mut self, preset: &'static str, map: &[(u16, u16)]) -> bool {
        self.stop |= self.cancel_on_stage;
        self.staged = Some((preset, map.to_vec()));
        self.accept_map && !map.is_empty()
    }

    fn now(&self) -> Duration {
        self.clock.get()
    }
    fn cancelled(&self) -> bool {
        self.stop
    }
    fn write(&mut self, payload: &[u8], output: Output) -> io::Result<()> {
        super::ensure(self.writes.len()<16384,"offline command budget exceeded")?;
        self.writes.push((payload.to_vec(), output));
        let on_write = std::rc::Rc::clone(&self.on_write);
        on_write(self, payload, output)
    }
    fn read(&mut self, buffer: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        super::ensure(self.now()<Duration::from_secs(120),"offline simulated time limit")?;
        if let Some(step) = self.read_steps.pop_front() {
            let waits = step?;
            if waits != 0 {
                self.clock.set(deadline);
                self.read_steps.push_front(Ok(waits - 1));
                return Ok(None);
            }
        }
        let Some(reply) = self.replies.pop_front() else {
            self.clock.set(deadline);
            return Ok(None);
        };
        if reply.is_empty() {
            self.stop = true;
            return Ok(None);
        }
        super::ensure(reply.len()<=buffer.len(),"offline report too long")?;
        buffer[..reply.len()].copy_from_slice(&reply);
        self.wait(Duration::from_millis(1));
        Ok(Some(reply.len()))
    }
    fn wait(&self, duration: Duration) {
        self.clock.set(self.now() + duration);
    }
    fn discard_pending(&mut self) -> io::Result<()> {
        self.require_idle()
    }
    fn require_idle(&mut self) -> io::Result<()> {
        super::ensure(self.replies.is_empty(),"unexpected backlog")
    }
}

