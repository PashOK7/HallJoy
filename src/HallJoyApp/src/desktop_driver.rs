//! The native prompt only selects an action. Verification and installation
//! remain on the existing worker. Never launch when dismissed.
use crate::os::prompts::{self, Driver, Prompt};
use super::{egui,tr};
use std::{io,sync::mpsc};

#[derive(Default)]
pub(super) struct Setup {
    suppressed:bool,
    prompt:Option<Prompt<Driver>>,
    result:Option<mpsc::Receiver<io::Result<crate::os::resources::Outcome>>>,
}

impl Setup {
    pub(super) fn active(&self)->bool{self.prompt.is_some()}

    pub(super) fn draw(&mut self,ctx:&egui::Context,owner:isize,missing:bool,visible:bool)->io::Result<()>{
        self.draw_with(ctx,owner,missing,visible,|text| {
            let text = text.map(super::locale::plain);
            prompts::driver(ctx, owner, text.each_ref().map(|label| &**label))
        })
    }

    fn draw_with(&mut self, ctx: &egui::Context, owner: isize, missing: bool, visible: bool,
        ask: impl FnOnce([&str; 8]) -> io::Result<Prompt<Driver>>) -> io::Result<()>
    {
        if let Some(result)=&self.result {
            let result=match result.try_recv(){
                Ok(ready)=>ready,
                Err(mpsc::TryRecvError::Disconnected)=>Err(io::Error::other("ViGEmBus setup stopped.")),
                Err(mpsc::TryRecvError::Empty)=>{
                    ctx.request_repaint_after(std::time::Duration::from_millis(250));
                    return Ok(());
                }
            };
            self.result=None;
            return match result{
                Ok(crate::os::resources::Outcome::Ready)=>Ok(()),
                Ok(crate::os::resources::Outcome::Reboot)=>Err(io::Error::other(tr(
                    "ViGEmBus installation completed and Windows requires a restart.\n\nRestart Windows, then launch HallJoy again."
                ).to_owned())),
                Err(e) if matches!(e.raw_os_error(),Some(1223|1602))=>Ok(()),
                Err(e)=>Err(e)
            };
        }
        let choice = if let Some(prompt) = &self.prompt {
            let Some(answer) = prompt.poll() else {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
                return Ok(());
            };
            self.prompt = None;
            self.suppressed = true;
            answer?
        } else {
            if !visible || !missing || self.suppressed || owner == 0 { return Ok(()); }
            self.suppressed = true;
            self.prompt = Some(ask([
                tr("HallJoy dependency required"),
                tr("ViGEmBus is required for the virtual Xbox controller"),
                tr("HallJoy includes the official ViGEmBus 1.22.0 installer. Its SHA-256 and Windows publisher signature are verified before launch. No download is required."),
                tr("Install ViGEmBus 1.22.0 (recommended)\nRun the verified installer embedded in HallJoy. Windows will ask for administrator approval."),
                tr("Open the official release page\nUse the browser to download and install ViGEmBus yourself."),
                tr("Continue without virtual gamepad output\nHallJoy will open without creating an Xbox controller."),
                tr("Publisher: Nefarius Software Solutions e.U."),
                tr("ViGEmBus is required for the virtual Xbox controller.\n\nYes: install the verified copy embedded in HallJoy.\nNo: open the official ViGEmBus 1.22.0 page.\nCancel: continue without virtual gamepad output."),
            ])?);
            return Ok(());
        };
        match choice{
            Driver::Install=>{
                let (tx,rx)=mpsc::channel();
                let wake=ctx.clone();
                std::thread::Builder::new().name("HallJoy driver setup".into()).spawn(move||{
                    let _=tx.send(crate::os::resources::install());
                    wake.request_repaint();
                })?;
                self.result=Some(rx);
            }
            Driver::Website=>{
                let url = "https://github.com/nefarius/ViGEmBus/releases/tag/v1.22.0";
                super::links::open(ctx, url, &tr("Windows could not open the official ViGEmBus page.\n\n{0}").replace("{0}", url));
            }
            Driver::Skip=>{}
        }
        Ok(())
    }
}
#[test]fn no_automatic_setup_in_the_background(){
    let ctx=egui::Context::default();
    let mut setup=Setup::default();
    setup.draw(&ctx,1,true,false).unwrap();
    assert!(!setup.active());
    setup.draw(&ctx,1,false,true).unwrap();
    assert!(!setup.active());
    setup.draw(&ctx,0,true,true).unwrap();
    assert!(!setup.active());
    setup.draw_with(&ctx,1,true,true,|labels| {
        assert!(labels[3].contains("1.22.0"));
        Ok(Prompt::answered(Driver::Skip))
    }).unwrap();
    assert!(setup.active() && setup.result.is_none());
    setup.draw_with(&ctx,1,true,true,|_|panic!("second dialog")).unwrap();
    assert!(!setup.active() && setup.suppressed && setup.result.is_none());
}
