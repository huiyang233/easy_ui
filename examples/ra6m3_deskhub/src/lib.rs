//! Shared library exports for host unit tests AND the Mac desktop simulator (`deskhub_desktop`).

#![no_std]

pub mod i18n;
pub mod net {
    pub mod protocol;
}
pub mod state;
pub mod storage;
pub mod ui;

pub use net::protocol;
