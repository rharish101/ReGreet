// SPDX-FileCopyrightText: 2021 Maximilian Moser <maximilian.moser@tuwien.ac.at>
// SPDX-FileCopyrightText: 2022 The ReGreet Authors
//
// SPDX-License-Identifier: GPL-3.0-or-later AND MIT

//! The main logic for the greeter

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use gettextrs::gettext;
use greetd_ipc::{AuthMessageType, ErrorType, Response};
use relm4::{
    AsyncComponentSender, Component, Controller,
    gtk::{
        MediaFile, MediaStream, MessageType,
        gdk::{Display, Monitor, Paintable, Texture},
        gio::File,
        prelude::*,
    },
};
use tokio::{sync::Mutex, time::sleep};

use crate::cache::Cache;
use crate::client::{AuthStatus, GreetdClient};
use crate::config::Config;
use crate::sysutil::{SessionInfo, SessionType, SysUtil};

use super::{
    messages::{CommandMsg, UserSessInfo},
    widget::clock::Clock,
};

const NOTIF_CLEAR_DELAY: u64 = 5;

/// Load a static image as a texture.
///
/// Returns `None` if the image is animated, in which case it should be played with GStreamer.
pub(super) async fn load_image(path: &str) -> Result<Option<Texture>, Box<glycin::ErrorCtx>> {
    let image = glycin::Loader::new(File::for_path(path))
        .load()
        .await
        .map_err(Box::new)?;
    let texture = image.next_frame().await.map_err(Box::new)?.texture();
    if image.next_frame().await.is_ok() {
        // Another frame available, so this image is animated; fall back to GStreamer.
        Ok(None)
    } else {
        Ok(Some(texture))
    }
}

#[derive(PartialEq)]
pub(super) enum InputMode {
    None,
    Secret,
    Visible,
}

// Fields only set by the model, that are meant to be read only by the widgets
#[tracker::track]
pub(super) struct Updates {
    /// Notification message to be shown to the user below the prompt
    pub(super) notif_msg: Option<String>,
    /// Type of the notification to be shown to the user
    pub(super) notif_type: MessageType,
    /// Notification timer version: prevents earlier timer clearing out later notifications
    pub(super) notif_ver: u32,
    /// Text in the password field
    pub(super) input: String,
    /// Whether the username is being entered manually
    pub(super) manual_user_mode: bool,
    /// Whether the session is being entered manually
    pub(super) manual_sess_mode: bool,
    /// Input prompt sent by greetd for text input
    pub(super) input_prompt: String,
    /// Whether the user is currently entering a secret, something visible or nothing
    pub(super) input_mode: InputMode,
    /// ID of the active session
    pub(super) active_session_id: Option<String>,
    /// Time that is displayed
    pub(super) time: String,
    /// Monitor where the window is displayed
    pub(super) monitor: Option<Monitor>,
    /// Background image/video; `None` means no background (the theme background is shown)
    pub(super) background: Option<Paintable>,
    /// Whether the next background change should be animated (crossfaded)
    #[do_not_track]
    pub(super) background_animate: bool,
}

impl Updates {
    pub(super) fn is_input(&self) -> bool {
        self.input_mode != InputMode::None
    }
}

/// Capitalize the first letter of the string.
fn capitalize(string: &str) -> String {
    let mut chars = string.chars();
    match chars.next() {
        None => string.to_string(),
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

/// Greeter model that holds its state
pub struct Greeter {
    /// Client to communicate with greetd
    pub(super) greetd_client: Arc<Mutex<GreetdClient>>,
    /// System utility to get available users and sessions
    pub(super) sys_util: SysUtil,
    /// The cache that persists between logins
    pub(super) cache: Cache,
    /// The config for this greeter
    pub(super) config: Config,
    /// Session info set after pressing login
    pub(super) sess_info: Option<UserSessInfo>,
    /// The updates from the model that are read by the view
    pub(super) updates: Updates,
    /// Is it run as demo
    pub(super) demo: bool,
    /// The clock widget
    pub(super) clock: Controller<Clock>,
    /// Has the first click of the login button been handled previously?
    first_login_handled: bool,
    /// The session ID currently chosen in the sessions dropdown
    selected_sess_id: Option<String>,
    /// Path of the background that is currently shown or being loaded
    bg_path: Option<String>,
    /// Generation of the latest background request, used to discard stale loads
    bg_generation: u64,
    /// Already loaded backgrounds, keyed by their path
    bg_cache: HashMap<String, Paintable>,
}

impl Greeter {
    pub(super) async fn new(config_path: &Path, demo: bool) -> Self {
        let config = Config::new(config_path);

        let updates = Updates {
            notif_msg: None,
            notif_type: MessageType::Info,
            notif_ver: 0,
            input: String::new(),
            manual_user_mode: false,
            manual_sess_mode: false,
            input_mode: InputMode::None,
            input_prompt: String::new(),
            active_session_id: None,
            tracker: 0,
            time: "".to_string(),
            monitor: None,
            background: None,
            background_animate: false,
        };
        let greetd_client = Arc::new(Mutex::new(
            GreetdClient::new(demo)
                .await
                .expect("Couldn't initialize greetd client"),
        ));

        let clock = Clock::builder()
            .launch(config.widget.clock.clone())
            .detach();

        Self {
            greetd_client,
            sys_util: SysUtil::new(&config)
                .await
                .expect("Couldn't read available users and sessions"),
            cache: Cache::new(),
            sess_info: None,
            config,
            updates,
            demo,
            clock,
            first_login_handled: false,
            selected_sess_id: None,
            bg_path: None,
            bg_generation: 0,
            bg_cache: HashMap::new(),
        }
    }

    /// Make the greeter full screen over the first monitor.
    #[instrument(skip(self, sender))]
    pub(super) fn choose_monitor(
        &mut self,
        display_name: &str,
        sender: &AsyncComponentSender<Self>,
    ) {
        let display = match Display::open(Some(display_name)) {
            Some(display) => display,
            None => {
                error!("Couldn't get display with name: {display_name}");
                return;
            }
        };

        let mut chosen_monitor = None;
        for monitor in display
            .monitors()
            .into_iter()
            .filter_map(|item| {
                item.ok()
                    .and_then(|object| object.downcast::<Monitor>().ok())
            })
            .filter(Monitor::is_valid)
        {
            let sender = sender.clone();
            monitor.connect_invalidate(move |monitor| {
                let display_name = monitor.display().name();
                sender.oneshot_command(async move { CommandMsg::MonitorRemoved(display_name) })
            });
            if chosen_monitor.is_none() {
                // Choose the first monitor.
                chosen_monitor = Some(monitor);
            }
        }

        self.updates.set_monitor(chosen_monitor);
    }

    /// Run a command and log any errors in a background thread.
    fn run_cmd(command: &[String], sender: &AsyncComponentSender<Self>) {
        let mut process = Command::new(&command[0]);
        process.args(command[1..].iter());
        // Run the command and check its output in a separate thread, so as to not block the GUI.
        sender.spawn_command(move |_| match process.output() {
            Ok(output) => {
                if !output.status.success() {
                    if let Ok(err) = std::str::from_utf8(&output.stderr) {
                        error!("Failed to launch command: {err}")
                    } else {
                        error!("Failed to launch command: {:?}", output.stderr)
                    }
                }
            }
            Err(err) => error!("Failed to launch command: {err}"),
        });
    }

    /// Event handler for clicking the "Reboot" button
    ///
    /// This reboots the PC.
    #[instrument(skip_all)]
    pub(super) fn reboot_click_handler(&self, sender: &AsyncComponentSender<Self>) {
        if self.demo {
            info!("demo: skip reboot");
            return;
        }
        info!("Rebooting");
        Self::run_cmd(&self.config.get_sys_commands().reboot, sender);
    }

    /// Event handler for clicking the "Power-Off" button
    ///
    /// This shuts down the PC.
    #[instrument(skip_all)]
    pub(super) fn poweroff_click_handler(&self, sender: &AsyncComponentSender<Self>) {
        if self.demo {
            info!("demo: skip shutdown");
            return;
        }
        info!("Shutting down");
        Self::run_cmd(&self.config.get_sys_commands().poweroff, sender);
    }

    /// Event handler for clicking the "Cancel" button
    ///
    /// This cancels the created session and goes back to the user/session chooser.
    #[instrument(skip_all)]
    pub(super) async fn cancel_click_handler(&mut self) {
        if let Err(err) = self.greetd_client.lock().await.cancel_session().await {
            warn!("Couldn't cancel greetd session: {err}");
        };
        self.updates.set_input(String::new());
        self.updates.set_input_mode(InputMode::None);
    }

    /// Create a greetd session, i.e. start a login attempt for the current user.
    async fn create_session(&mut self, sender: &AsyncComponentSender<Self>) {
        let username = if let Some(username) = self.get_current_username() {
            username
        } else {
            // No username found (which shouldn't happen), so we can't create the session.
            return;
        };

        // Before trying to create a session, check if the session command (if manually entered) is
        // valid.
        if self.updates.manual_sess_mode {
            let info = self.sess_info.as_ref().expect("No session info set yet");
            if shlex::split(info.sess_text.as_str()).is_none() {
                // This must be an invalid command.
                self.display_error(
                    sender,
                    "Invalid session command",
                    &format!("Invalid session command: {}", info.sess_text),
                );
                return;
            };
            debug!("Manually entered session command is parsable");
        };

        info!("Creating session for user: {username}");

        // Create a session for the current user.
        let response = self
            .greetd_client
            .lock()
            .await
            .create_session(&username)
            .await
            .unwrap_or_else(|err| {
                panic!("Failed to create session for username '{username}': {err}",)
            });

        self.handle_greetd_response(sender, response).await;
    }

    /// This function handles a greetd response as follows:
    /// - if the response indicates authentication success, start the session
    /// - if the response is an authentication message:
    ///     - for info and error messages (no input request), display/log the text and send an empty authentication response to greetd.
    ///       This allows for immediate greetd updates when using authentication procedures that don't use text input.
    ///       Also reset input mode to `None`
    ///     - for input requests (visible/secret), set the input mode accordingly and return
    /// - if the response is an error, display it and return
    ///
    /// This way of handling responses allows for composite authentication procedures, e.g.:
    /// 1. Fingerprint
    /// 2. Password
    pub(super) async fn handle_greetd_response(
        &mut self,
        sender: &AsyncComponentSender<Self>,
        response: Response,
    ) {
        match response {
            Response::Success => {
                if self.config.skip_selection() && !self.first_login_handled {
                    // This happens when the last logged-in user has no password or any other auth
                    // set. Since the login button is auto-clicked, it would've otherwise logged
                    // them in without any possibility of changing the user or session!
                    warn!("Preventing auto-login for user without auth: cancelling session");
                    self.cancel_click_handler().await
                } else {
                    // Authentication was successful and the session may be started.
                    // This may happen on the first request, in which case logging in
                    // as the given user requires no authentication.
                    info!("Successfully logged in; starting session");
                    self.start_session(sender).await
                }
                return;
            }
            Response::AuthMessage {
                auth_message,
                auth_message_type,
            } => {
                let auto_select_msg = if self.config.skip_selection() && !self.first_login_handled {
                    self.sess_info
                        .as_ref()
                        .and_then(|s| s.sess_id.as_ref())
                        .map(|s| format!("Auto-selecting session \"{s}\""))
                } else {
                    None
                };

                match auth_message_type {
                    AuthMessageType::Secret => {
                        // Greetd has requested input that should be hidden
                        // e.g.: a password
                        info!("greetd asks for a secret auth input: {auth_message}");
                        self.updates.set_input_mode(InputMode::Secret);
                        self.updates.set_input(String::new());

                        let auth_msg = auth_message.trim_end().to_string();
                        if auth_msg == "Password:" {
                            self.updates.set_input_prompt(gettext("Password:"));
                        } else if auth_msg == "One-Time Password:" {
                            self.updates.set_input_prompt(gettext("One-Time Password:"));
                        } else {
                            // this else-block should never be reached
                            self.updates.set_input_prompt(auth_msg);
                        }
                        if let Some(msg) = auto_select_msg {
                            self.display_info(sender, &msg, "Skipped user/session selection");
                        }
                        return;
                    }
                    AuthMessageType::Visible => {
                        // Greetd has requested input that need not be hidden
                        info!("greetd asks for a visible auth input: {auth_message}");
                        self.updates.set_input_mode(InputMode::Visible);
                        self.updates.set_input(String::new());
                        self.updates
                            .set_input_prompt(auth_message.trim_end().to_string());
                        if let Some(msg) = auto_select_msg {
                            self.display_info(sender, &msg, "Skipped user/session selection");
                        }
                        return;
                    }
                    AuthMessageType::Info => {
                        // Greetd has sent an info message that should be displayed
                        // e.g.: asking for a fingerprint
                        info!("greetd sent an info: {auth_message}");
                        self.updates.set_input_mode(InputMode::None);
                        self.display_info(
                            sender,
                            &capitalize(&auth_message),
                            &format!("Authentication message info from greetd: {auth_message}"),
                        );
                    }
                    AuthMessageType::Error => {
                        // Greetd has sent an error message that should be displayed and logged
                        self.updates.set_input_mode(InputMode::None);
                        self.display_error(
                            sender,
                            &capitalize(&auth_message),
                            &format!("Authentication message error from greetd: {auth_message}"),
                        );
                    }
                }
            }
            Response::Error {
                description,
                error_type,
            } => {
                // some general response error. This can be an authentication failure or a general error
                let display_text = match &error_type {
                    ErrorType::AuthError => gettext("Authentication failed").to_string(),
                    _ => format!("Login failed: {}", capitalize(&description)),
                };
                self.display_error(
                    sender,
                    &display_text,
                    &format!("Error from greetd: {description}"),
                );

                // In case this is an authentication error (e.g. wrong password), the session should be cancelled.
                if let ErrorType::AuthError = error_type {
                    self.cancel_click_handler().await
                }
                return;
            }
        }

        debug!("Sending empty auth response to greetd");
        let client = Arc::clone(&self.greetd_client);
        sender.oneshot_command(async move {
            debug!("Sending empty auth response to greetd");
            let response = client
                .lock()
                .await
                .send_auth_response(None)
                .await
                .unwrap_or_else(|err| panic!("Failed to respond to greetd: {err}"));
            CommandMsg::HandleGreetdResponse(response)
        });
    }

    /// Event handler for selecting a different username in the `ComboBoxText`
    ///
    /// This changes the session in the combo box according to the last used session of the current user.
    #[instrument(skip_all)]
    pub(super) fn user_change_handler(&mut self) {
        let username = if let Some(username) = self.get_current_username() {
            username
        } else {
            // No username found (which shouldn't happen), so we can't change the session.
            return;
        };

        if let Some(last_session) = self.cache.get_last_session(&username) {
            // Set the last session used by this user in the session combo box.
            self.updates
                .set_active_session_id(Some(last_session.to_string()));
        } else {
            // Last session not found, so skip changing the session.
            info!("Last session for user '{username}' missing");
        };
    }

    /// Event handler for selecting a different session in the sessions dropdown
    pub(super) fn session_change_handler(
        &mut self,
        sender: &AsyncComponentSender<Self>,
        sess_id: Option<String>,
    ) {
        self.selected_sess_id = sess_id;
        self.refresh_background(sender);
    }

    /// Load and show the background for the initial session, waiting until it's loaded.
    ///
    /// This is meant to be called during init, so that the first frame has the right background.
    pub(super) async fn init_background(&mut self, sess_id: Option<String>) {
        self.selected_sess_id = sess_id;
        let Some(path) = self
            .config
            .get_background_for_session(self.selected_sess_id.as_deref())
            .map(str::to_string)
        else {
            return;
        };
        debug!(
            "Initial background for session {:?}: {path}",
            self.selected_sess_id
        );
        self.bg_path = Some(path.clone());
        let texture = load_image(&path).await.unwrap_or_else(|err| {
            debug!("Couldn't load '{path}' as a static image ({err}), trying as a video");
            None
        });
        self.background_loaded_handler(self.bg_generation, path, texture);
    }

    /// Show the background for the current session, loading it if needed.
    ///
    /// When the session is entered manually, the global background is used.
    pub(super) fn refresh_background(&mut self, sender: &AsyncComponentSender<Self>) {
        let sess_id = if self.updates.manual_sess_mode {
            None
        } else {
            self.selected_sess_id.as_deref()
        };
        let path = self
            .config
            .get_background_for_session(sess_id)
            .map(str::to_string);

        if path == self.bg_path {
            // Same background as the one shown or being loaded, so nothing to do.
            return;
        }
        debug!("Switching background for session {sess_id:?} to: {path:?}");
        self.bg_path.clone_from(&path);
        // Invalidate any pending loads.
        self.bg_generation += 1;

        let Some(path) = path else {
            self.show_background(None);
            return;
        };

        if let Some(paintable) = self.bg_cache.get(&path).cloned() {
            self.show_background(Some(paintable));
            return;
        }

        let generation = self.bg_generation;
        let cmd_sender = sender.command_sender().clone();
        // Glycin's loader is run on the GTK main loop (it's async and doesn't block the UI).
        relm4::spawn_local(async move {
            let texture = match load_image(&path).await {
                Ok(texture) => texture,
                Err(err) => {
                    debug!("Couldn't load '{path}' as a static image ({err}), trying as a video");
                    None
                }
            };
            cmd_sender.emit(CommandMsg::BackgroundLoaded {
                generation,
                path,
                texture,
            });
        });
    }

    /// Handle a background that was loaded asynchronously.
    pub(super) fn background_loaded_handler(
        &mut self,
        generation: u64,
        path: String,
        texture: Option<Texture>,
    ) {
        let paintable: Paintable = if let Some(texture) = texture {
            texture.upcast()
        } else {
            if !Path::new(&path).is_file() {
                warn!("Background file not found: {path}");
            }
            let media = MediaFile::for_filename(&path);
            media.set_loop(true);
            media.connect_error_notify(|media| {
                if let Some(err) = media.error() {
                    warn!("Couldn't play background as a video: {err}");
                }
            });
            media.upcast()
        };
        self.bg_cache.insert(path.clone(), paintable.clone());

        if generation != self.bg_generation {
            debug!("Discarding stale background: {path}");
            return;
        }
        self.show_background(Some(paintable));
    }

    /// Set the background to be shown by the view, pausing any previous video.
    fn show_background(&mut self, paintable: Option<Paintable>) {
        if let Some(media) = self
            .updates
            .background
            .as_ref()
            .and_then(|old| old.downcast_ref::<MediaStream>())
        {
            media.pause();
        }
        if let Some(media) = paintable
            .as_ref()
            .and_then(|new| new.downcast_ref::<MediaStream>())
        {
            media.play();
        }
        // The initial background is applied without animation during init (see `init_background`),
        // so all later changes can be crossfaded.
        self.updates.background_animate = true;
        self.updates.set_background(paintable);
    }

    /// Event handler for clicking the "Login" button
    ///
    /// This does one of the following, depending of the state of authentication:
    ///     - Begins a login attempt for the given user
    ///     - Submits the entered password for logging in and starts the session
    #[instrument(skip_all)]
    pub(super) async fn login_click_handler(
        &mut self,
        sender: &AsyncComponentSender<Self>,
        input: String,
    ) {
        // Check if a password is needed. If not, then directly start the session.
        let auth_status = self.greetd_client.lock().await.get_auth_status().clone();
        match auth_status {
            AuthStatus::Done => {
                // No password is needed, but the session should've been already started by
                // `create_session`.
                warn!("No password needed for current user, but session not already started");
                self.start_session(sender).await;
            }
            AuthStatus::InProgress => {
                self.send_input(sender, input).await;
            }
            AuthStatus::NotStarted => {
                self.create_session(sender).await;
            }
        };
        self.first_login_handled = true;
    }

    /// Send the entered input for logging in.
    async fn send_input(&mut self, sender: &AsyncComponentSender<Self>, input: String) {
        // Reset the password field, for convenience when the user has to re-enter a password.
        self.updates.set_input(String::new());

        // Send the password, as authentication for the current user.
        let resp = self
            .greetd_client
            .lock()
            .await
            .send_auth_response(Some(input))
            .await
            .unwrap_or_else(|err| panic!("Failed to send input: {err}"));

        self.handle_greetd_response(sender, resp).await;
    }

    /// Get the currently selected username.
    fn get_current_username(&self) -> Option<String> {
        let info = self.sess_info.as_ref().expect("No session info set yet");
        if self.updates.manual_user_mode {
            debug!(
                "Retrieved username '{}' through manual entry",
                info.user_text
            );
            Some(info.user_text.to_string())
        } else if let Some(username) = &info.user_id {
            // Get the currently selected user's ID, which should be their username.
            debug!("Retrieved username '{username}' from options");
            Some(username.to_string())
        } else {
            error!("No username entered");
            None
        }
    }

    /// Get the currently selected session name (if available) and command.
    fn get_current_session_info(
        &mut self,
        sender: &AsyncComponentSender<Self>,
    ) -> (Option<String>, Option<SessionInfo>) {
        let info = self.sess_info.as_ref().expect("No session info set yet");
        if self.updates.manual_sess_mode {
            debug!(
                "Retrieved session command '{}' through manual entry",
                info.sess_text
            );
            if let Some(cmd) = shlex::split(info.sess_text.as_str()) {
                (
                    None,
                    Some(SessionInfo {
                        command: cmd,
                        sess_type: SessionType::Unknown,
                    }),
                )
            } else {
                // This must be an invalid command.
                self.display_error(
                    sender,
                    "Invalid session command",
                    &format!("Invalid session command: {}", info.sess_text),
                );
                (None, None)
            }
        } else if let Some(session) = &info.sess_id {
            // Get the currently selected session.
            debug!("Retrieved current session: {session}");
            if let Some(sess_info) = self.sys_util.get_sessions().get(session.as_str()) {
                (Some(session.to_string()), Some(sess_info.clone()))
            } else {
                // Shouldn't happen, unless there are no sessions available.
                let error_msg = format!("Session '{session}' not found");
                self.display_error(sender, &error_msg, &error_msg);
                (None, None)
            }
        } else {
            let username = if let Some(username) = self.get_current_username() {
                username
            } else {
                // This shouldn't happen, because a session should've been created with a username.
                unimplemented!("Trying to create session without a username");
            };
            warn!("No entry found; using default login shell of user: {username}",);
            if let Some(cmd) = self.sys_util.get_shells().get(username.as_str()) {
                (
                    None,
                    Some(SessionInfo {
                        command: vec![cmd.clone()],
                        sess_type: SessionType::Unknown,
                    }),
                )
            } else {
                // No login shell exists.
                let error_msg = "No session or login shell found";
                self.display_error(sender, error_msg, error_msg);
                (None, None)
            }
        }
    }

    /// Start the session for the selected user.
    async fn start_session(&mut self, sender: &AsyncComponentSender<Self>) {
        // Get the session command.
        let (session, info) = if let (session, Some(info)) = self.get_current_session_info(sender) {
            (session, info)
        } else {
            // Error handling should be inside `get_current_session_info`, so simply return.
            return;
        };

        // Generate env string that will be passed to greetd when starting the session
        let env = self.config.get_env();
        let mut environment = Vec::with_capacity(env.len() + 1);
        match info.sess_type {
            SessionType::X11 => {
                environment.push("XDG_SESSION_TYPE=x11".to_string());
            }
            SessionType::Wayland => {
                environment.push("XDG_SESSION_TYPE=wayland".to_string());
            }
            SessionType::Unknown => {}
        };
        for (k, v) in env {
            environment.push(format!("{k}={v}"));
        }

        if let Some(username) = self.get_current_username() {
            self.cache.set_last_user(&username);
            if let Some(session) = session {
                self.cache.set_last_session(&username, &session);
            }
            debug!("Updated cache with current user: {username}");
        }

        if !self.demo {
            info!("Saving cache to disk");
            if let Err(err) = self.cache.save() {
                error!("Error saving cache to disk: {err}");
            }
        }

        // Start the session.
        let response = self
            .greetd_client
            .lock()
            .await
            .start_session(info.command, environment)
            .await
            .unwrap_or_else(|err| panic!("Failed to start session: {err}"));

        match response {
            Response::Success => {
                info!("Session successfully started");
                std::process::exit(0);
            }

            Response::AuthMessage { .. } => unimplemented!(),

            Response::Error { description, .. } => {
                self.cancel_click_handler().await;
                self.display_error(
                    sender,
                    "Failed to start session",
                    &format!("Failed to start session; error: {description}"),
                );
            }
        }
    }

    /// Show a notification to the user.
    fn display_notif(&mut self, sender: &AsyncComponentSender<Self>, display_text: &str) {
        self.updates.set_notif_msg(Some(display_text.to_string()));

        let version = self.updates.notif_ver + 1;
        self.updates.set_notif_ver(version);
        sender.oneshot_command(async move {
            sleep(Duration::from_secs(NOTIF_CLEAR_DELAY)).await;
            CommandMsg::ClearNotif(version)
        });
    }

    /// Show an error message to the user.
    fn display_error(
        &mut self,
        sender: &AsyncComponentSender<Self>,
        display_text: &str,
        log_text: &str,
    ) {
        self.updates.set_notif_type(MessageType::Error);
        error!("{log_text}");
        self.display_notif(sender, display_text);
    }

    /// Show an info message to the user.
    fn display_info(
        &mut self,
        sender: &AsyncComponentSender<Self>,
        display_text: &str,
        log_text: &str,
    ) {
        self.updates.set_notif_msg(Some(display_text.to_string()));
        info!("{log_text}");
        self.display_notif(sender, display_text);
    }
}

impl Drop for Greeter {
    fn drop(&mut self) {
        // Cancel any created session, just to be safe.
        let client = Arc::clone(&self.greetd_client);
        tokio::spawn(async move {
            client
                .lock()
                .await
                .cancel_session()
                .await
                .expect("Couldn't cancel session on exit.")
        });
    }
}
