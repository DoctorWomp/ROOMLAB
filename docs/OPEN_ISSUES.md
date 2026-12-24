# Open issues / next actions

1. Clean Windows 11 account smoke (T61, T63): unzip → launch → four rooms → exit → relaunch; and a
   machine without WebView2.
2. Bundle a tested CPU `llama-server.exe` + DLLs as Release B after license review (MIT) and a clean
   machine test; add GUI coverage for Managed start/stop.
3. Vision relay (T51/C003) with a verified vision model route and cached, attributed reports.
4. OS credential storage (Windows Credential Manager) for cloud keys.
5. Folder mount picker for agent knowledge (backend `import_mount_file` + `safe_join` exist).
6. Optional LLM narrator using the existing grounding validator with fallback to the deterministic renderer.
7. ASSISTED/SELF_ORGANIZING org proposals (agent-proposed diffs with operator approval).
8. Playback: render the chat timeline per frame (currently event list).
9. Larger benchmark matrix (more repeats, multiple models, non-reasoning model comparison).
10. There is no form for adding a private note in the app yet (the command exists), so the "OK to use in public"
    switch currently applies to built-in notes and notes agents write.
11. Model-backed speech in Story rooms isn't labelled with the model id (`world.rs` posts without `model_id`).
