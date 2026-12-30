use super::*;
use std::{fs, path::Path};
use together::{i18n::Language, runtime::Runtime};

fn setup(root: &Path) -> Runtime {
    let store = Store::open(root).unwrap();
    let mut profile = Profile {
        language: Language::Zh,
        ..Default::default()
    };
    let mut agent = team().remove(0);
    agent.id = 0;
    agent.engine.path = std::env::current_exe().unwrap();
    store.save_agent(&mut profile, agent).unwrap();
    let (mut task, ticket) = start();
    task.members.get_mut(&HOST).unwrap().session = Some("old".into());
    task.finish(&profile.agents, ticket, Ok("答复".into()));
    profile.current = task.id;
    store.profile(&profile).unwrap();
    store.task(&task).unwrap();
    drop(store);
    Runtime::open(root).unwrap()
}

#[test]
fn switching_is_live_and_keeps_an_independent_original() {
    let home = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    let mut runtime = setup(home.path());
    let old = runtime.root().to_owned();
    let old_cwd = runtime.profile().agents[0].cwd.clone();
    fs::create_dir(old_cwd.join("空 目录")).unwrap();
    let data = vec![72; 100_037];
    fs::write(old_cwd.join(".project"), &data).unwrap();
    let mut other = runtime.profile().agents[0].copy_draft();
    other.cwd = external.path().into();
    runtime.save_agent(other).unwrap();
    let outside = runtime.profile().agents[1].clone();
    let target = runtime.migration_target(parent.path()).unwrap();
    let job = runtime.begin_migration(target.clone()).unwrap();
    assert!(!old.join("data-location.json").exists());
    runtime.finish_migration(job).unwrap();
    assert_eq!(runtime.root(), target);
    assert!(Runtime::open(home.path()).is_err());
    assert!(Store::open(&target).is_err());
    let managed = &runtime.profile().agents[0];
    assert!(managed.cwd.starts_with(target.join("workspaces")));
    assert!(managed.cwd.join("空 目录").is_dir());
    assert_eq!(fs::read(managed.cwd.join(".project")).unwrap(), data);
    assert_eq!(runtime.profile().agents[1], outside);
    fs::write(managed.cwd.join(".project"), "changed").unwrap();
    runtime.rename_chat(3, "new title").unwrap();
    let backup = Store::open(&old).unwrap();
    let (profile, tasks) = backup.load().unwrap();
    assert_eq!(profile.agents[0].cwd, old_cwd);
    assert_eq!(fs::read(old_cwd.join(".project")).unwrap(), data);
    assert_eq!(tasks[&3].title, "话题");
    assert_eq!(tasks[&3].members[&HOST].session.as_deref(), Some("old"));
    drop(backup);
    drop(runtime);

    let mut reopened = Runtime::open(home.path()).unwrap();
    assert_eq!(reopened.root(), target);
    assert_eq!(reopened.profile().language, Language::Zh);
    assert_eq!(reopened.profile().current, 3);
    assert_eq!(reopened.chats()[&3].title, "new title");
    let mut next = reopened.chats()[&3].clone();
    next.send_user("下一条".into()).unwrap();
    let job = next.schedule(&reopened.profile().agents).remove(0);
    assert!(job.session.is_none());
    assert!(job.agent.cwd.starts_with(&target));

    // Repeated changes update the same launch pointer and never need the intermediate disk.
    let second = tempfile::tempdir().unwrap();
    let last = reopened.migration_target(second.path()).unwrap();
    let job = reopened.begin_migration(last.clone()).unwrap();
    reopened.finish_migration(job).unwrap();
    drop(reopened);
    drop(parent);
    assert_eq!(Runtime::open(home.path()).unwrap().root(), last);
    fs::rename(&last, second.path().join("offline")).unwrap();
    assert!(Runtime::open(home.path()).is_err());
    assert!(!last.exists());
}

#[test]
fn changing_folders_refuses_nested_paths_and_racing_destinations() {
    let home = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let mut runtime = setup(home.path());
    assert!(runtime.migration_target(home.path()).is_err());
    assert!(
        runtime
            .migration_target(&runtime.profile().agents[0].cwd)
            .is_err()
    );
    let target = runtime.migration_target(parent.path()).unwrap();

    assert!(!target.exists());
    fs::create_dir(&target).unwrap();
    fs::write(target.join("mine"), "keep").unwrap();
    assert!(runtime.migration_target(parent.path()).is_err());
    let job = runtime.begin_migration(target.clone()).unwrap();
    assert!(runtime.finish_migration(job).is_err());
    assert_eq!(fs::read_to_string(target.join("mine")).unwrap(), "keep");
    assert!(!home.path().join("data-location.json").exists());
}

#[test]
fn missing_or_invalid_history_cannot_publish_a_partial_copy() {
    let home = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let mut runtime = setup(home.path());
    let target = runtime.migration_target(parent.path()).unwrap();
    let file = home.path().join("tasks/3.json");
    fs::remove_file(&file).unwrap();
    let job = runtime.begin_migration(target.clone()).unwrap();
    assert!(runtime.finish_migration(job).is_err());
    assert!(!target.exists());
    fs::write(&file, "invalid").unwrap();
    let job = runtime.begin_migration(target.clone()).unwrap();
    assert!(runtime.finish_migration(job).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "invalid");
    assert!(!target.exists());
    assert!(!home.path().join("data-location.json").exists());
    runtime.rename_chat(3, "still writable").unwrap();
    drop(runtime);
    assert_eq!(
        Store::open(home.path()).unwrap().load().unwrap().1[&3].title,
        "still writable"
    );
}

#[cfg(unix)]
#[test]
fn links_are_never_followed_and_failed_activation_releases_the_new_folder() {
    let home = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let mut runtime = setup(home.path());
    let target = runtime.migration_target(parent.path()).unwrap();
    let link = runtime.profile().agents[0].cwd.join("outside");
    std::os::unix::fs::symlink(parent.path(), &link).unwrap();
    let job = runtime.begin_migration(target.clone()).unwrap();
    assert!(runtime.finish_migration(job).is_err());
    assert!(!target.exists());
    fs::remove_file(link).unwrap();

    let job = runtime.begin_migration(target.clone()).unwrap();
    let pointer = home.path().join("data-location.json");
    fs::write(&pointer, "invalid").unwrap();
    assert!(runtime.finish_migration(job).is_err());
    assert_eq!(fs::read_to_string(pointer).unwrap(), "invalid");
    assert!(!target.exists());
    assert!(Store::open(home.path()).is_err());
}
