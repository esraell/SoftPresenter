//! Upkeep from the command line, each through the code the window's key calls: reading a kept
//! sign-in again (VoxLive's and Canva Sync's Try Again, the notices' Try Again on the entry that
//! says macOS kept the saved sign-ins from SoftPresenter), stopping what Canva Sync has under
//! way, and Remote Control's Make a New Certificate.
//!
//! A read of a kept sign-in may have the computer ask the person at it first, so those are at
//! the computer only (closed to remote pages, Stream Deck keys and assistants), and refused
//! while something is up and the display with the menu bar is an output, where macOS would ask
//! on an audience screen, as the notices' Try Again is.

use crate::control::Reply;

impl crate::App {
    /// Whether macOS may ask here now: not on an audience screen. The words of the refusal
    /// otherwise.
    fn keychain_may_ask(&self) -> Result<(), String> {
        let Some(running) = self.running.as_ref() else { return Ok(()) };
        let state = &running.home_state;
        if self.show.anything_live() && crate::notices::keychain::menu_bar_is_output(&state.displays, &state.screens) {
            return Err("macOS would ask on an audience screen: clear the screens first, then try again.".to_owned());
        }
        Ok(())
    }

    /// `voxlive retry`: VoxLive's Try Again, when its key kept on this computer couldn't be read.
    pub(crate) fn voxlive_retry(&mut self) -> Result<Reply, String> {
        self.keychain_may_ask()?;
        if !self.voxlive.read_key_again() {
            return Err(format!(
                "VoxLive: {}. Only a key kept here that couldn't be read is read again.",
                self.voxlive.status.words()
            ));
        }
        crate::applog::event("voxlive", "reading the key kept on this computer again, as asked");
        Ok(Reply::done(
            "Reading the VoxLive key kept on this computer again; the computer may ask first. sp voxlive says how it went.",
        ))
    }

    /// `canva retry`: Canva Sync's Try Again, when its sign-in kept on this computer couldn't be
    /// read.
    pub(crate) fn canva_retry(&mut self) -> Result<Reply, String> {
        self.keychain_may_ask()?;
        if !self.canva.read_sign_in_again() {
            return Err("Canva Sync's sign-in isn't waiting to be read again: only one kept here that the computer \
                        wouldn't let SoftPresenter read is."
                .to_owned());
        }
        Ok(Reply::done(
            "Reading Canva Sync's sign-in kept on this computer again; the computer may ask first. sp canva says how it went.",
        ))
    }

    /// `canva stop`: Stop, while a sign-in waits for the browser or a sync is under way (the
    /// only times the window shows it). The video in the media bin stays as it was.
    pub(crate) fn canva_stop(&mut self) -> Result<Reply, String> {
        if !self.canva.phase.busy() {
            return Err("Nothing of Canva Sync's is under way to stop.".to_owned());
        }
        let doing = self.canva.phase.words();
        self.canva.stop();
        Ok(Reply::done(format!("Stopping ({doing}); the video in the media bin stays as it was.")))
    }

    /// `notices answer N keychain:try-again`: the Try Again on the entry that says macOS kept
    /// the saved sign-ins from SoftPresenter, as its click: each is read again, one at a time.
    pub(crate) fn notices_keychain_again(&mut self, id: u64) -> Result<Reply, String> {
        let running = self.running.as_mut().ok_or("The app isn't ready.")?;
        let notices = &mut running.home_state.notices;
        let mark = notices.mark();
        if !notices.ask_keychain_again(id) {
            return Err(format!("Notice {id} isn't the one about saved sign-ins macOS kept from SoftPresenter."));
        }
        self.tick_keychain_notices();
        let running = self.running.as_ref().ok_or("The app isn't ready.")?;
        // Refused (macOS would ask on an audience screen): the notices say why.
        if let Some(said) = running.home_state.notices.said_since(mark) {
            return Err(said.to_owned());
        }
        Ok(Reply::done("Reading the saved sign-ins again, one at a time; the computer may ask first."))
    }

    /// `remote certificate new`: Make a New Certificate, with a new key: devices see a new
    /// fingerprint, and the browser's warning, again. Remote Control, if on, listens again with it.
    pub(crate) fn remote_certificate_new(&mut self) -> Result<Reply, String> {
        let bridge = self.remote_bridge();
        self.remote.new_certificate(move || bridge)?;
        self.remote_preview_source();
        let fingerprint = self.remote.fingerprint().unwrap_or_default().to_owned();
        Ok(Reply::with(
            format!("A new certificate is made. Its key fingerprint (SHA-256) is {fingerprint}."),
            serde_json::json!({ "fingerprint": fingerprint }),
        ))
    }
}
