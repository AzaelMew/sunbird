use plugin_harness::{
   Message,
   Method,
   scenario,
};

scenario!(shows_only_on_my_own_messages, |app| {
   let row = app.action("Quick Delete");
   assert!(row.shown_on(&Message::new(900).by(app.me())));
   assert!(!row.shown_on(&Message::new(901)));
});

scenario!(deletes_without_a_toast, |app| {
   app.reply(Method::Delete, "/channels/500/messages/900", 204);
   app.action("Quick Delete")
      .press(&Message::new(900).in_channel(500).by(app.me()));
   assert_eq!(app.requests(), [(
      Method::Delete,
      "/channels/500/messages/900".to_owned()
   )]);
   assert_eq!(app.toasts(), [""; 0]);
});

scenario!(says_when_discord_refuses, |app| {
   app.reply(Method::Delete, "/channels/500/messages/900", 403);
   app.action("Quick Delete")
      .press(&Message::new(900).in_channel(500).by(app.me()));
   assert_eq!(app.toasts(), ["Delete failed: Discord returned HTTP 403"]);
});
