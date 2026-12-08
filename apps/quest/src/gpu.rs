//! How long the GPU spends on the passes that decide whether the headset holds its rate: the
//! theatre, the glow and the movie's picture, from GL_EXT_disjoint_timer_query, logged every few
//! seconds, while any of them runs, as the time each takes in an average display frame.

use std::time::{Duration, Instant};

use glow::HasContext;

const TIME_ELAPSED: u32 = 0x88BF;
const GPU_DISJOINT: u32 = 0x8FBB;
const QUERY_RESULT: u32 = 0x8866;
const QUERY_RESULT_AVAILABLE: u32 = 0x8867;
/// Queries in flight; a pass goes untimed while they are all waiting on the GPU.
const QUERIES: usize = 64;
const EVERY: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    Theatre,
    Glow,
    Picture,
}

pub struct Timers {
    /// A ring of queries: those from `oldest` up to `next` wait for their results.
    queries: Vec<(glow::Query, Pass)>,
    oldest: usize,
    next: usize,
    running: bool,
    total_ns: [u64; 3],
    frames: u32,
    since: Instant,
}

impl Timers {
    /// `None` without GL_EXT_disjoint_timer_query.
    pub fn new(gl: &glow::Context) -> Option<Self> {
        if !gl
            .supported_extensions()
            .contains("GL_EXT_disjoint_timer_query")
        {
            log::info!("gpu: no timer queries");
            return None;
        }
        // SAFETY: the context is current.
        let queries = (0..QUERIES)
            .map(|_| unsafe { gl.create_query() }.map(|q| (q, Pass::Theatre)))
            .collect::<Result<Vec<_>, _>>()
            .inspect_err(|e| log::warn!("gpu: timer queries: {e}"))
            .ok()?;
        Some(Self {
            queries,
            oldest: 0,
            next: 0,
            running: false,
            total_ns: [0; 3],
            frames: 0,
            since: Instant::now(),
        })
    }

    /// Starts timing `pass`, unless every query is still in flight; whether it did.
    pub fn begin(&mut self, gl: &glow::Context, pass: Pass) -> bool {
        if self.running || self.next - self.oldest == QUERIES {
            return false;
        }
        let slot = &mut self.queries[self.next % QUERIES];
        slot.1 = pass;
        // SAFETY: a query of this context, not running: TIME_ELAPSED queries do not nest.
        unsafe { gl.begin_query(TIME_ELAPSED, slot.0) };
        self.running = true;
        true
    }

    pub fn end(&mut self, gl: &glow::Context) {
        if std::mem::take(&mut self.running) {
            // SAFETY: the query `begin` started.
            unsafe { gl.end_query(TIME_ELAPSED) };
            self.next += 1;
        }
    }

    /// Takes the results the GPU has finished, once a display frame; every few seconds logs what
    /// each pass took in an average frame.
    pub fn frame(&mut self, gl: &glow::Context) {
        // SAFETY: the context is current; the queries are its own and have ended.
        unsafe {
            let mut taken_ns = [0u64; 3];
            while self.oldest < self.next {
                let (query, pass) = self.queries[self.oldest % QUERIES];
                if gl.get_query_parameter_u32(query, QUERY_RESULT_AVAILABLE) == 0 {
                    break;
                }
                taken_ns[pass as usize] += gl.get_query_parameter_u64(query, QUERY_RESULT);
                self.oldest += 1;
            }
            // GL_EXT_disjoint_timer_query: a disjoint event (a clock change, a context switch)
            // spoils results in flight, so the flag is read after the results it covers.
            if gl.get_parameter_i32(GPU_DISJOINT) == 0 {
                for (total, taken) in self.total_ns.iter_mut().zip(taken_ns) {
                    *total += taken;
                }
            }
        }
        self.frames += 1;
        if self.since.elapsed() < EVERY {
            return;
        }
        if self.total_ns.iter().any(|&ns| ns > 0) {
            let ms = |pass: Pass| self.total_ns[pass as usize] as f64 / 1e6 / self.frames as f64;
            log::info!(
                "gpu: theatre {:.2} ms, glow {:.2} ms, picture {:.2} ms (a frame, over {} frames)",
                ms(Pass::Theatre),
                ms(Pass::Glow),
                ms(Pass::Picture),
                self.frames
            );
        }
        self.total_ns = [0; 3];
        self.frames = 0;
        self.since = Instant::now();
    }
}
