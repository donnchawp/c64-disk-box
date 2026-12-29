//! Which way the window is drawn. Slint uses OpenGL if the computer seems to have it, but it can still fail when the window opens.
/// Tells a new start of the app to draw with the processor.
const SLOWLY: &str = "--draw-with-processor";
/// Slint reads its choice from here.
pub const CHOICE: &str = "SLINT_BACKEND";
pub const PROCESSOR: &str = "winit-software";

pub struct Drawing { pub slow: bool, chosen: bool }
impl Drawing {
    /// `chosen` is whether somebody already told Slint how to draw.
    pub fn new(arguments: impl IntoIterator<Item = String>, chosen: bool) -> Drawing { Drawing { slow: arguments.into_iter().any(|a| a == SLOWLY), chosen } }
    /// What to start the app again with after a failure, if there is something left to try.
    pub fn next(&self) -> Option<String> { (!self.slow && !self.chosen).then(|| SLOWLY.into()) }
}
