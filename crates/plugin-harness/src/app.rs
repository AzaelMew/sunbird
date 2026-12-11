//! A started plugin as its tests drive it.

use std::{
   env,
   process::Command,
   thread,
};

use phoenix_runtime::{
   Decoration,
   PluginState,
   Rendered,
};
use serde::Serialize;

use crate::{
   recorder::{
      ACCOUNT,
      Host,
      RECORDER,
   },
   session::{
      Paths,
      Session,
   },
};

/// Names the client a child process runs a scenario as.
const AS: &str = "SUNBIRD_TEST_HOST";

/// An HTTP method of Discord's API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
   Get,
   Post,
   Put,
   Patch,
   Delete,
}

impl Method {
   const ALL: [Self; 5] = [Self::Get, Self::Post, Self::Put, Self::Patch, Self::Delete];

   pub(crate) const fn name(self) -> &'static str {
      match self {
         Self::Get => "GET",
         Self::Post => "POST",
         Self::Put => "PUT",
         Self::Patch => "PATCH",
         Self::Delete => "DELETE",
      }
   }

   pub(crate) fn named(name: &str) -> Option<Self> {
      Self::ALL.into_iter().find(|method| method.name() == name)
   }
}

#[derive(Serialize)]
struct Author {
   id:       String,
   username: String,
   bot:      bool,
}

/// A message as Discord's API and gateway spell one.
#[derive(Serialize)]
pub struct Message {
   id:         String,
   channel_id: String,
   author:     Author,
   content:    String,
   #[serde(skip_serializing_if = "Option::is_none")]
   nonce:      Option<String>,
}

impl Message {
   /// Message `id` from someone else, in channel 1.
   #[must_use]
   pub fn new(id: u64) -> Self {
      Self {
         id:         id.to_string(),
         channel_id: "1".to_owned(),
         author:     Author {
            id:       (ACCOUNT + 1).to_string(),
            username: "someone".to_owned(),
            bot:      false,
         },
         content:    String::new(),
         nonce:      None,
      }
   }

   #[must_use]
   pub fn by(mut self, user: u64) -> Self {
      self.author.id = user.to_string();
      self
   }

   #[must_use]
   pub fn in_channel(mut self, channel: u64) -> Self {
      self.channel_id = channel.to_string();
      self
   }

   #[must_use]
   pub fn saying(mut self, content: &str) -> Self {
      content.clone_into(&mut self.content);
      self
   }

   /// The snowflake the sending client made up, which dates the send.
   #[must_use]
   pub fn nonce(mut self, nonce: u64) -> Self {
      self.nonce = Some(nonce.to_string());
      self
   }

   fn json(&self) -> String {
      serde_json::to_string(self).expect("a message's fields are strings and a bool")
   }
}

/// The plugin under test, started and on.
pub struct App {
   session: Session,
   host:    Host,
}

impl App {
   /// The client the plugin runs in.
   #[must_use]
   pub const fn host(&self) -> Host {
      self.host
   }

   /// The signed-in user.
   #[must_use]
   pub const fn me(&self) -> u64 {
      ACCOUNT
   }

   /// Answers the plugin's `method path` requests to Discord with `status`
   /// from here on. Without an answer a request fails as it does offline.
   pub fn reply(&self, method: Method, path: &str, status: u16) {
      RECORDER.reply(method, path, status);
   }

   /// The message menu row labelled `label`.
   ///
   /// # Panics
   ///
   /// When the plugin added no such row.
   #[must_use]
   pub fn action(&self, label: &str) -> Action<'_> {
      let id = RECORDER.action(label).unwrap_or_else(|| {
         panic!(
            "no message action {label:?} as {}, the plugin called:\n{}",
            self.host,
            self.session.trace().join("\n")
         )
      });
      Action { app: self, id }
   }

   /// Delivers gateway event `event`, like `MESSAGE_CREATE`, with `message`.
   ///
   /// # Panics
   ///
   /// When the Discord build has no such event.
   pub fn gateway(&self, event: &str, message: &Message) {
      let frame = format!(r#"{{"t":{event:?},"d":{}}}"#, message.json());
      assert!(
         self.session.receive(&frame).expect("the plugin settles"),
         "the Discord build has no {event}"
      );
   }

   /// What the plugin draws at `spot` for the thing with `id`, by priority.
   #[must_use]
   pub fn decorations(&self, spot: Decoration, id: u64) -> Vec<Rendered> {
      phoenix_runtime::wasm_decorate(spot, id)
   }

   /// The requests the plugin sent to Discord's API, in order.
   #[must_use]
   pub fn requests(&self) -> Vec<(Method, String)> {
      RECORDER.requests()
   }

   /// The toasts the plugin showed, in order.
   #[must_use]
   pub fn toasts(&self) -> Vec<String> {
      RECORDER.toasts()
   }
}

/// A row a plugin added to the message menu.
pub struct Action<'app> {
   app: &'app App,
   id:  u64,
}

impl Action<'_> {
   /// Whether the row shows in the menu of `message`.
   ///
   /// # Panics
   ///
   /// When the plugin could not be asked.
   #[must_use]
   pub fn shown_on(&self, message: &Message) -> bool {
      phoenix_runtime::wasm_action_asked(self.id, &message.json())
         .expect("the plugin answers whether its row shows")
   }

   /// Presses the row in the menu of `message` and waits for the plugin to
   /// finish with it.
   ///
   /// # Panics
   ///
   /// When the plugin is still running ten seconds later.
   pub fn press(&self, message: &Message) {
      phoenix_runtime::wasm_action_press(self.id, None, &message.json());
      self.app.session.wait().expect("the plugin settles");
   }
}

/// Runs the body of [`scenario!`](crate::scenario) `test`, whose module is
/// named after its plugin.
///
/// The runtime starts once per process, so the test's own process only
/// starts one child per client `SUNBIRD_EVENTS` has a Discord build for,
/// each running this test alone, and the child starts the plugin and runs
/// `body`. A client the plugin's manifest leaves out is skipped.
///
/// # Panics
///
/// When `body` fails as some client, with what that child printed, or when
/// there is no client to run as.
pub fn run(test: &str, body: impl FnOnce(&App)) {
   // Without the test binary's own crate name, as the test harness spells it.
   let test = test.split_once("::").map_or(test, |(_, rest)| rest);
   let plugin = test
      .rsplit("::")
      .nth(1)
      .unwrap_or_default()
      .replace('_', "-");

   if let Some(host) = env::var(AS).ok().and_then(|host| host.parse::<Host>().ok()) {
      let paths = Paths::from_env(host).unwrap_or_else(|err| panic!("{err}"));
      let session = Session::start(&paths, host, &plugin).unwrap_or_else(|err| panic!("{err}"));
      match session.state().unwrap_or_else(|err| panic!("{err}")) {
         PluginState::Unsupported { .. } => {},
         PluginState::On => body(&App { session, host }),
         state => panic!("{plugin} did not start as {host}: {state:?}"),
      }
      return;
   }

   let this = env::current_exe().expect("the test binary has a path");
   let hosts = Paths::hosts().unwrap_or_else(|err| panic!("{err}"));
   assert!(!hosts.is_empty(), "SUNBIRD_EVENTS has no <host>.events");
   let failures = thread::scope(|scope| {
      hosts
         .into_iter()
         .map(|host| {
            let mut child = Command::new(&this);
            child
               .args([test, "--exact", "--nocapture", "--test-threads=1"])
               .env(AS, host.to_string());
            (host, scope.spawn(move || child.output()))
         })
         .collect::<Vec<_>>()
         .into_iter()
         .filter_map(|(host, child)| {
            let ran = child.join().ok()?.expect("the test binary starts");
            (!ran.status.success()).then(|| {
               format!(
                  "as {host}:\n{}",
                  String::from_utf8_lossy(&ran.stderr).trim_end()
               )
            })
         })
         .collect::<Vec<String>>()
   });
   assert!(failures.is_empty(), "{}", failures.join("\n"));
}
