#[cfg(target_os = "ios")]
pub mod clipboard;
#[cfg(target_os = "ios")]
mod cloud;
#[cfg(target_os = "ios")]
mod permissions;
#[cfg(any(target_os = "ios", test))]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod store;

#[cfg(target_os = "ios")]
pub mod extensions;

#[cfg(target_os = "ios")]
mod host;
#[cfg(target_os = "ios")]
mod native;
#[cfg(target_os = "ios")]
mod screens;
#[cfg(target_os = "ios")]
pub use host::run;
