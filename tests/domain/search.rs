use super::*;

#[test]
fn legacy_turn_output_uses_the_visible_heading_for_search_without_rewriting_history() {
    use together::i18n::Language;
    let mut task = Task::new(1, "巡检");
    for title in ["成员输出（未发送）", "Agent output (unsent)"] {
        task.activity(2, Activity::new(title, "巡检结束", Status::Info));
    }
    let before = serde_json::to_string(&task).unwrap();
    for (language, heading) in [(Language::Zh, "本轮输出"), (Language::En, "Turn output")] {
        language.activate();
        assert_eq!(search_team(&task, heading).len(), 2);
        let hits = search_team(&task, "结束");
        assert_eq!(hits.len(), 2);
        for hit in hits {
            assert_eq!(hit.offset, heading.len() + 1 + "巡检".len());
        }
    }
    assert_eq!(serde_json::to_string(&task).unwrap(), before);
    let mut other = Activity::new("成员输出（未发送）", "details", Status::Failed);
    assert_eq!(other.display_title(), other.title);
    other.status = Status::Info;
    other.key = "call-1".into();
    assert_eq!(other.display_title(), other.title);
}

#[test]
fn search_finds_literal_title_and_message_matches_in_main_chat_only() {
    let (mut t, host) = start();
    call(
        &mut t,
        host,
        json!({"action":"direct","to":2,"text":"内部讨论"}),
    );
    t.activity(HOST, Activity::new("内部步骤", "内部参数", Status::Success));
    t.finish(&team(), host, Ok("答复中有 K 和 [A+B]".into()));
    t.send_user("再确认 [a+b]".into()).unwrap();
    t.rename("新标题 [A+B]").unwrap();
    assert!(search_chats([&t], "内部").is_empty());
    let title = search_chats([&t], " 新标题 ");
    assert_eq!(title.len(), 1);
    assert!(title[0].message.is_none());
    let hits = search_chats([&t], " [a+b] ");
    assert_eq!(hits.len(), 2);
    for (hit, expected) in hits.iter().zip(["[a+b]", "[A+B]"]) {
        let text = &hit.message.unwrap().chat().unwrap().text;
        assert_eq!(&text[hit.offset..], expected);
    }
    assert_eq!(search_chats([&t], "k").len(), 1);
    assert_eq!(search_chats([&t], "用户原话").len(), 1);
}

#[test]
fn recent_chats_and_message_search_sort_by_relevant_time() {
    let mut first = Task::new(1, "old");
    first.send_user("keyword".into()).unwrap();
    first.send_user("follow-up".into()).unwrap();
    let mut second = Task::new(2, "next");
    second.send_user("Keyword".into()).unwrap();
    first.entries[0].time = 10;
    first.entries[1].time = 30;
    second.entries[0].time = 20;
    second.pinned = true;
    let recent = search_chats([&first, &second], "  ");
    assert_eq!(recent.len(), 2);
    assert!(recent.iter().all(|hit| hit.message.is_none()));
    assert_eq!(recent[0].task.id, 1);
    let matches = search_chats([&first, &second], "keyword");
    assert_eq!(matches[0].task.id, 2);
    assert_eq!(matches[1].time, 10);
}
