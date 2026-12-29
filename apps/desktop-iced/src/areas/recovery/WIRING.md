# Wiring the recovery area

Wired in `app`: `App.recovery`, `Message::Recovery`, `App::recovery_out` (toasts and errors).

- Opened by `settings::Out::RecoverAccount` (`Msg::OpenRecover`), `settings::Out::OpenRecoveryLink`,
  `dialogs::Out::Recovery` (`Msg::OpenLink`) and `first_run::Out::RecoverWithGuardians` (after the first-run screen
  closed). `OpenLink` routes as the web UI's `openRecoveryLink`: `recover/` opens the guardian's dialog, `guardians/`
  starts or feeds a recovery, `approve/` is added to the running recovery, anything else is an error toast.
- `layers(&kit)` go with the other areas' layers in `app/view.rs` (the dialog, and "Cancel this recovery?" over it).
- `on_event` marks the area stale on `EngineEvent::RecoveryChanged` while the recovery dialog is open; `flush` reads
  `Engine::recovery` again (`Dirty::recovery`).

Texts and rules live in `dissent_ui_model::recovery`. Tests: `tests.rs` (simulator, plus one loopback flow) and
`testing::ui::recovery_opens_from_settings_and_from_a_link_over_the_app`.
