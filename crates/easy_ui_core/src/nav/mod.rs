//! Multi-page navigation module: zero-allocation fixed-depth `NavStack`, resident `Router`, and memory-saving `LazyRouter`.

mod lazy_router;
mod router;
mod stack;
mod transition;

pub use lazy_router::LazyRouter;
pub use router::{EmptyPages, PageList, PagePair, Router};
pub use stack::NavStack;
pub use transition::PageTransition;
