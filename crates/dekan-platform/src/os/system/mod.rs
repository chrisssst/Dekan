mod identity;
mod launch;

pub use identity::user_profile;
pub use identity::version;
pub use launch::autostart;
pub use launch::elevation;
pub use launch::process;

pub mod authenticode;
pub mod watch;
