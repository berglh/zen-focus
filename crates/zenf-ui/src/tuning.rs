//! What the two tuning panes share: running `zenf` as root, and the last reading, so that one
//! password fills both.

use std::cell::RefCell;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::gio;
use zenf_core::pbo::{self, Reading};

/// By its full path, so that nothing else on `PATH` can stand in for it
const PKEXEC: &str = "/usr/bin/pkexec";
/// The exit code of `pkexec` when the password dialog is closed
const DISMISSED: i32 = 126;

type Listener = Rc<dyn Fn(&Reading)>;

#[derive(Default)]
pub struct Hub {
    latest: RefCell<Option<Reading>>,
    listeners: RefCell<Vec<Listener>>,
}

impl Hub {
    pub fn latest(&self) -> Option<Reading> {
        self.latest.borrow().clone()
    }

    pub fn subscribe(&self, listener: impl Fn(&Reading) + 'static) {
        self.listeners.borrow_mut().push(Rc::new(listener));
    }

    pub fn publish(&self, reading: Reading) {
        self.latest.replace(Some(reading.clone()));
        let listeners = self.listeners.borrow().clone();
        for listener in listeners {
            listener(&reading);
        }
    }
}

/// The `zenf` command line tool beside this program. In a development build it is in a folder
/// the user can write to: packaging has to install it root-owned (see the plan).
fn helper() -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("zenf"))
}

/// Run `zenf` as root with these arguments, which asks for the password. `None` when the
/// password dialog was closed.
pub async fn run(arguments: &[String]) -> Result<Option<Reading>, String> {
    let helper = helper().map_err(|error| error.to_string())?;
    let mut command: Vec<&OsStr> = vec![OsStr::new(PKEXEC), helper.as_os_str()];
    command.extend(arguments.iter().map(OsStr::new));
    let process = gio::Subprocess::newv(
        &command,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    )
    .map_err(|error| error.to_string())?;
    let (output, errors) = process
        .communicate_utf8_future(None)
        .await
        .map_err(|error| error.to_string())?;
    if process.is_successful() {
        return output
            .and_then(|output| pbo::parse(&output))
            .map(Some)
            .ok_or_else(|| "The answer could not be understood".to_owned());
    }
    if process.has_exited() && process.exit_status() == DISMISSED {
        return Ok(None);
    }
    Err(errors
        .map(|errors| errors.trim().to_owned())
        .filter(|errors| !errors.is_empty())
        .unwrap_or_else(|| "zenf failed without saying why".to_owned()))
}
