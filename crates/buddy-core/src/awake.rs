/// Keeps the computer from sleeping while downloads are active.
#[derive(Default)]
pub struct KeepAwake {
    #[cfg(feature = "desktop")]
    guard: Option<keepawake::KeepAwake>,
}

impl KeepAwake {
    #[allow(unused_variables)]
    pub fn update(&mut self, active: usize, enabled: bool) {
        #[cfg(feature = "desktop")]
        {
            if active > 0 && enabled {
                if self.guard.is_none() {
                    self.guard = keepawake::Builder::default()
                        .idle(true)
                        .sleep(true)
                        .reason("Downloading")
                        .app_name("Download Buddy")
                        .app_reverse_domain("com.downloadbuddy.app")
                        .create()
                        .ok();
                }
            } else {
                self.guard = None;
            }
        }
    }
}
