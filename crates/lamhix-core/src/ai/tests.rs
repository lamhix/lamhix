use super::*;

fn ask(provider: Provider, model: &str) -> Ask {
    Ask {
        provider,
        model: model.into(),
        effort: None,
        instructions: "Be brief.".into(),
        turns: vec![Turn::mine("Hi"), Turn::theirs("Hello"), Turn::mine("Why?")],
        files: Default::default(),
        web: false,
    }
}

fn body(provider: Provider, model: &str) -> (Request, Value) {
    let request = request(&ask(provider, model), "secret").unwrap();
    let body = serde_json::from_str(request.body.as_deref().unwrap()).unwrap();
    (request, body)
}

fn hear(provider: Provider, reply: &str) -> (String, Option<Event>) {
    let mut text = String::new();
    for line in reply.lines() {
        match read(provider, line) {
            Some(Event::Text(more)) => {
                text.push_str(&more);
                if let Some(end) = ends(provider, line) {
                    return (text, Some(end));
                }
            }
            Some(end) => return (text, Some(end)),
            None => {}
        }
    }
    (text, None)
}

#[test]
fn every_provider_is_found_by_its_id() {
    for provider in Provider::ALL {
        assert_eq!(Provider::by_id(provider.id()), Some(provider));
    }
    assert_eq!(Provider::by_id("other"), None);
}

#[test]
fn chatgpt_and_openai_are_asked_the_same_way() {
    for provider in [Provider::ChatGpt, Provider::OpenAi] {
        let (request, body) = body(provider, "gpt-6.2-sol");
        assert_eq!(request.url, "https://api.openai.com/v1/responses");
        assert_eq!(
            request.headers[0],
            ("authorization", "Bearer secret".into())
        );
        assert_eq!(
            (&body["store"], &body["stream"]),
            (&json!(false), &json!(true))
        );
        assert_eq!(body["input"][1]["role"], "assistant");
        assert_eq!(body["instructions"], "Be brief.");
    }
}

#[test]
fn claude_hands_on_what_it_turns_down_where_it_can() {
    let (request, asked) = body(Provider::Claude, "claude-opus-5-6");
    assert_eq!(request.url, "https://api.anthropic.com/v1/messages");
    assert_eq!(asked["fallbacks"], "default");
    assert!(
        request
            .headers
            .iter()
            .any(|(name, _)| *name == "anthropic-beta")
    );
    assert!(request.headers.contains(&("x-api-key", "secret".into())));
    let (request, asked) = body(Provider::Claude, "claude-haiku-5-5");
    assert!(asked["fallbacks"].is_null());
    assert!(
        !request
            .headers
            .iter()
            .any(|(name, _)| *name == "anthropic-beta")
    );
}

#[test]
fn gemini_and_ollama_have_their_own_shapes() {
    let (request, asked) = body(Provider::Gemini, "gemini-4-neon");
    assert!(
        request
            .url
            .ends_with("/models/gemini-4-neon:streamGenerateContent?alt=sse")
    );
    assert!(!request.url.contains("secret"));
    assert_eq!(asked["contents"][1]["role"], "model");
    let (request, asked) = body(Provider::Ollama, "llama");
    assert!(request.url.ends_with("/api/chat"));
    assert_eq!(asked["messages"][0]["role"], "system");
}

#[test]
fn ollama_can_be_elsewhere() {
    for (host, url) in [
        (None, "http://127.0.0.1:11434/api"),
        (Some("0.0.0.0"), "http://127.0.0.1:11434/api"),
        (Some(":8000"), "http://127.0.0.1:8000/api"),
        (Some("desk:8000"), "http://desk:8000/api"),
        (Some("desk"), "http://desk:11434/api"),
        (Some("https://ai.example/"), "https://ai.example/api"),
    ] {
        assert_eq!(ollama(host), url, "{host:?}");
    }
}

#[test]
fn claude_code_can_only_answer() {
    let question = ask(Provider::ClaudeCode, "");
    assert_eq!(request(&question, ""), None);
    let (args, input) = program(&question);
    let at = args.iter().position(|arg| arg == "--tools").unwrap();
    assert_eq!(args[at + 1], "");
    assert!(args.contains(&"--safe-mode".into()) && !args.contains(&"--model".into()));
    assert!(
        input.ends_with("User: Hi\n\nYou: Hello\n\nUser: Why?"),
        "{input}"
    );
    assert!(!args.iter().any(|arg| arg.contains("Why?")));
    let one = Ask {
        turns: vec![Turn::mine("Hi")],
        ..ask(Provider::ClaudeCode, "opus")
    };
    let (args, input) = program(&one);
    assert_eq!(
        (input.as_str(), args.last().unwrap().as_str()),
        ("Hi", "opus")
    );
}

#[test]
fn reads_openai() {
    let reply = r#"event: response.created
data: {"type":"response.created","response":{}}

data: {"type":"response.output_text.delta","delta":"Be"}
data: {"type":"response.output_text.delta","delta":"cause"}
data: {"type":"response.completed","response":{}}"#;
    assert_eq!(
        hear(Provider::ChatGpt, reply),
        ("Because".into(), Some(Event::Done))
    );
    let full = r#"data: {"type":"response.failed","response":{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"x"}}}"#;
    let Some(Event::Problem(problem)) = read(Provider::ChatGpt, full) else {
        panic!("no problem");
    };
    assert!(problem.contains("Settings › Usage"), "{problem}");
    let cut = r#"data: {"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}"#;
    assert_eq!(read(Provider::OpenAi, cut), Some(Event::Cut));
}

const CLAUDE_REPLY: [&str; 6] = [
    r#"{"type":"message_start","message":{"id":"m"}}"#,
    r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
    r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Because"}}"#,
    r#"{"type":"content_block_stop","index":1}"#,
    r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#,
    r#"{"type":"message_stop"}"#,
];

#[test]
fn reads_claude() {
    let reply = CLAUDE_REPLY
        .map(|data| format!("event: x\ndata: {data}\n"))
        .join("\n");
    assert_eq!(
        hear(Provider::Claude, &reply),
        ("Because".into(), Some(Event::Done))
    );
    let refused = r#"data: {"type":"message_delta","delta":{"stop_reason":"refusal"}}"#;
    assert_eq!(
        read(Provider::Claude, refused),
        Some(Event::Problem(REFUSED.into()))
    );
    let busy =
        r#"data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
    assert_eq!(
        read(Provider::Claude, busy),
        Some(Event::Problem("Overloaded".into()))
    );
}

#[test]
fn reads_claude_code() {
    let mut reply: Vec<String> = CLAUDE_REPLY
        .iter()
        .map(|event| format!(r#"{{"type":"stream_event","event":{event}}}"#))
        .collect();
    reply.insert(0, r#"{"type":"system","subtype":"init"}"#.into());
    reply.push(r#"{"type":"result","is_error":false,"result":"Because"}"#.into());
    let heard = hear(Provider::ClaudeCode, &reply.join("\n"));
    assert_eq!(heard, ("Because".into(), Some(Event::Done)));
    let out = r#"{"type":"result","is_error":true,"result":"Please run /login"}"#;
    assert_eq!(
        read(Provider::ClaudeCode, out),
        Some(Event::Problem(
            "Sign in to Claude first, in Settings › AI.".into()
        ))
    );
}

#[test]
fn reads_gemini() {
    let reply = r#"data: {"candidates":[{"content":{"parts":[{"text":"hm","thought":true},{"text":"Be"}]}}]}
data: {"candidates":[{"content":{"parts":[{"text":"cause"}]},"finishReason":"STOP"}]}"#;
    assert_eq!(
        hear(Provider::Gemini, reply),
        ("Because".into(), Some(Event::Done))
    );
    let blocked = r#"data: {"promptFeedback":{"blockReason":"SAFETY"}}"#;
    assert_eq!(
        read(Provider::Gemini, blocked),
        Some(Event::Problem(REFUSED.into()))
    );
}

#[test]
fn reads_ollama() {
    let reply = r#"{"message":{"role":"assistant","content":"Be"},"done":false}
{"message":{"role":"assistant","content":"cause"},"done":false}
{"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop"}"#;
    assert_eq!(
        hear(Provider::Ollama, reply),
        ("Because".into(), Some(Event::Done))
    );
    let gone = r#"{"error":"model 'x' not found"}"#;
    assert_eq!(
        read(Provider::Ollama, gone),
        Some(Event::Problem("model 'x' not found".into()))
    );
}

#[test]
fn says_what_is_wrong() {
    let key = explain(
        Provider::Claude,
        401,
        r#"{"error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
    );
    assert!(key.starts_with("Claude doesn't take this key"), "{key}");
    let key = explain(
        Provider::Gemini,
        400,
        r#"[{"error":{"code":400,"message":"API key not valid. Please pass a valid API key."}}]"#,
    );
    assert!(key.starts_with("Gemini doesn't take this key"), "{key}");
    assert!(explain(Provider::ChatGpt, 401, "").contains("Sign in"));
    assert!(explain(Provider::OpenAi, 429, "").contains("too much"));
    assert_eq!(
        explain(Provider::ChatGpt, 403, r#"{"detail":"Not here"}"#),
        "Not here"
    );
    assert_eq!(
        explain(Provider::Ollama, 404, r#"{"error":"no such model"}"#),
        "no such model"
    );
    assert_eq!(
        explain(Provider::Claude, 404, "<html>"),
        "Claude answered with error 404."
    );
}

#[test]
fn thinks_as_hard_as_told() {
    let with = |provider, model: &str, effort: Option<&str>| {
        let effort = effort.map(Into::into);
        let ask = Ask {
            effort,
            ..ask(provider, model)
        };
        let body = request(&ask, "secret").unwrap().body.unwrap();
        serde_json::from_str::<Value>(&body).unwrap()
    };
    let high = Some("high");
    assert_eq!(
        with(Provider::OpenAi, "gpt-6", high)["reasoning"]["effort"],
        "high"
    );
    assert_eq!(
        with(Provider::Claude, "claude-opus-5-6", high)["output_config"]["effort"],
        "high"
    );
    let gemini = with(Provider::Gemini, "gemini-4-neon", high);
    assert_eq!(
        gemini["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "HIGH"
    );
    assert_eq!(with(Provider::Ollama, "gpt-oss:20b", high)["think"], "high");
    assert!(with(Provider::OpenAi, "gpt-6", None)["reasoning"].is_null());
    assert!(with(Provider::Claude, "claude-opus-5-6", None)["output_config"].is_null());

    let ask = Ask {
        effort: high.map(Into::into),
        ..ask(Provider::ClaudeCode, "opus")
    };
    let (args, _) = program(&ask);
    assert!(args.ends_with(&["--model", "opus", "--effort", "high"].map(String::from)));
}

#[test]
fn looks_things_up_only_when_told() {
    let with = |provider, model: &str, web: bool| {
        let ask = Ask {
            web,
            ..ask(provider, model)
        };
        let body = request(&ask, "secret").unwrap().body.unwrap();
        serde_json::from_str::<Value>(&body).unwrap()["tools"].clone()
    };
    for (provider, model, tool) in [
        (Provider::ChatGpt, "gpt-6", r#""type":"web_search""#),
        (
            Provider::Claude,
            "claude-opus-5-6",
            r#""name":"web_search""#,
        ),
        (Provider::Gemini, "gemini-4-neon", "google_search"),
    ] {
        assert!(with(provider, model, true).to_string().contains(tool));
        assert!(with(provider, model, false).is_null());
    }
    let ask = Ask {
        web: true,
        ..ask(Provider::ClaudeCode, "")
    };
    let (args, _) = program(&ask);
    let at = args.iter().position(|arg| arg == "--tools").unwrap();
    assert_eq!(args[at + 1], "WebSearch");
    assert!(args.ends_with(&["--allowedTools", "WebSearch"].map(String::from)));
}

#[test]
fn says_where_an_answer_is_from() {
    let page = |title: &str, url: &str| Source {
        title: title.into(),
        url: url.into(),
    };
    let blue = page("Why blue", "https://www.example.com/blue?a=1");
    assert_eq!(blue.site(), "example.com");
    let openai = r#"data: {"type":"response.output_text.annotation.added","annotation":{"type":"url_citation","url":"https://www.example.com/blue?a=1","title":"Why blue"}}"#;
    let claude = r#"data: {"type":"content_block_delta","index":3,"delta":{"type":"citations_delta","citation":{"type":"web_search_result_location","url":"https://www.example.com/blue?a=1","title":"Why blue"}}}"#;
    for (provider, line) in [(Provider::OpenAi, openai), (Provider::Claude, claude)] {
        assert_eq!(
            read(provider, line),
            Some(Event::Sources(vec![blue.clone()]))
        );
    }
    let gemini = r#"data: {"candidates":[{"content":{"parts":[{"text":"."}]},"finishReason":"STOP","groundingMetadata":{"groundingChunks":[{"web":{"uri":"https://www.example.com/blue?a=1","title":"Why blue"}},{"web":{"uri":"javascript:x"}}]}}]}"#;
    assert_eq!(
        sources(Provider::Gemini, gemini),
        std::slice::from_ref(&blue)
    );
    assert_eq!(
        read(Provider::Gemini, gemini),
        Some(Event::Text(".".into()))
    );
    let search = r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","name":"WebSearch"}}}"#;
    assert_eq!(read(Provider::ClaudeCode, search), Some(Event::Searching));

    let answer = "It is **blue**.\n\n**Sources:**\n- [Why blue](https://www.example.com/blue?a=1)\n- [Air](https://air.example)\n";
    let (text, found) = take_sources(answer);
    assert_eq!(text, "It is **blue**.");
    assert_eq!(found, [blue, page("Air", "https://air.example")]);
    for whole in ["No pages.", "Sources:\nthe river and the lake", "Sources:"] {
        assert_eq!(take_sources(whole), (whole, Vec::new()));
    }
}

#[test]
fn a_choice_is_written_in_a_word_or_three() {
    for text in [
        "claude-code haiku low",
        "ollama qwen3:8b",
        "gemini",
        "claude-code default low",
    ] {
        assert_eq!(Choice::parse(text).unwrap().to_text(), text);
    }
    assert_eq!(Choice::parse("nobody"), None);
    assert_eq!(Choice::parse(""), None);
}

#[test]
fn knows_the_efforts_of_a_model() {
    let efforts = |provider, body: &str| models(provider, body).remove(0).efforts;
    let claude = r#"{"data":[{"id":"claude-a","capabilities":{"effort":{"supported":true,"max":{"supported":true},"low":{"supported":true},"xhigh":{"supported":false}}}}]}"#;
    assert_eq!(efforts(Provider::Claude, claude), ["low", "max"]);
    assert!(efforts(Provider::Claude, r#"{"data":[{"id":"claude-b"}]}"#).is_empty());
    let chatgpt = r#"{"models":[{"slug":"a","visibility":"list","supported_reasoning_levels":[{"effort":"none"},{"effort":"low"},{"effort":"xhigh"}]}]}"#;
    assert_eq!(efforts(Provider::ChatGpt, chatgpt), ["low", "xhigh"]);
    let usual = ["low", "medium", "high"];
    assert_eq!(usual_efforts("gpt-6.2-sol"), usual);
    assert_eq!(usual_efforts("gpt-oss:20b"), usual);
    assert_eq!(usual_efforts("gemini-4-neon"), usual);
    for none in [
        "gpt-4.1",
        "gpt-5-chat-latest",
        "gemini-2.5-flash",
        "llama3:8b",
    ] {
        assert!(usual_efforts(none).is_empty(), "{none}");
    }
}

#[test]
fn names_models_as_people_do() {
    for (id, name) in [
        ("claude-opus-5-6", "Opus 5.6"),
        ("claude-opus-5-6[1m]", "Opus 5.6"),
        ("claude-haiku-4-5-20251001", "Haiku 4.5"),
        ("gpt-6.2-sol", "GPT-6.2 Sol"),
        ("gemini-4-neon", "Gemini 4 Neon"),
        ("llama3:8b", "llama3:8b"),
    ] {
        assert_eq!(model_name(id), name);
    }
    let init = r#"{"type":"system","subtype":"init","model":"claude-opus-5-6"}"#;
    let heard = read(Provider::ClaudeCode, init);
    assert_eq!(heard, Some(Event::Model("claude-opus-5-6".into())));
}

#[test]
fn lists_only_models_that_write() {
    let ids = |provider, body: &str| -> Vec<String> {
        models(provider, body)
            .into_iter()
            .map(|model| model.id)
            .collect()
    };
    let chatgpt = r#"{"models":[{"slug":"a","display_name":"A","visibility":"list"},{"slug":"b","visibility":"hide"}]}"#;
    assert_eq!(ids(Provider::ChatGpt, chatgpt), ["a"]);
    let openai = r#"{"data":[{"id":"gpt-5","created":1},{"id":"gpt-6","created":2},{"id":"gpt-6-tts","created":3},{"id":"whisper","created":4}]}"#;
    assert_eq!(ids(Provider::OpenAi, openai), ["gpt-6", "gpt-5"]);
    let gemini = r#"{"models":[{"name":"models/gemini-4-neon","displayName":"Gemini 4 Neon","supportedGenerationMethods":["generateContent"]},{"name":"models/gemini-live-1","supportedGenerationMethods":["generateContent"]},{"name":"models/embed","supportedGenerationMethods":["embedContent"]}]}"#;
    assert_eq!(ids(Provider::Gemini, gemini), ["gemini-4-neon"]);
    let ollama = r#"{"models":[{"name":"llama3:8b"},{"name":"nomic-embed-text"}]}"#;
    assert_eq!(ids(Provider::Ollama, ollama), ["llama3:8b"]);
    assert_eq!(models(Provider::ClaudeCode, "")[0].id, "");
    assert!(models_request(Provider::ClaudeCode, "").is_none());
    assert!(models(Provider::Claude, "<html>").is_empty());
}

#[test]
fn a_question_comes_first_and_the_rest_last() {
    use crate::results::{Sources, build};
    let apps = [crate::results::tests::app("Files")];
    let frecency = crate::frecency::Frecency::default();
    let mut sources = Sources::new(&apps, &frecency, 0);
    let ids = |query: &str, sources: &Sources| -> Vec<String> {
        let items = build(&mut crate::search::Searcher::default(), query, sources);
        items.into_iter().map(|item| item.id).collect()
    };
    let without = ids("fix spelling", &sources);
    assert!(
        !without.iter().any(|id| id.starts_with("ai")),
        "{without:?}"
    );

    sources.ai = Some(Provider::Ollama);
    assert_eq!(ids("why is it blue?", &sources)[0], "ai-ask");
    let files = ids("files", &sources);
    assert_eq!(
        (files[0].as_str(), files.last().unwrap().as_str()),
        ("files", "ai-ask")
    );
    assert_eq!(ids("fix spelling", &sources)[0], "ai:fix");
    assert_eq!(ids("ai files", &sources), ["ai-ask"]);
    assert_eq!(ids("AI files", &sources), ["ai-ask"]);
    assert_eq!(after_prefix("Ai  قهوة"), Some("قهوة"));
    assert_eq!(after_prefix("قهوة"), None);
    assert_eq!(ids("ai ", &sources), [commands::CHATS]);
    assert_eq!(ids("AI", &sources)[0], commands::CHATS);
    assert_eq!(ids("ai screen", &sources)[0], crate::commands::ASK_SCREEN);
    assert!(!ids("f", &sources).contains(&"ai-ask".into()));
    let fix = crate::shortcuts::find("ai:fix", &sources).unwrap();
    assert!(crate::shortcuts::allowed(&fix));
}

#[test]
fn the_smallest_model_is_found_by_its_name() {
    let found = |ids: &[&str]| {
        let model = |id: &&str| Model {
            id: id.to_string(),
            title: String::new(),
            efforts: Vec::new(),
        };
        let models: Vec<Model> = ids.iter().map(model).collect();
        smallest(&models).map(|model| model.id.clone())
    };
    assert_eq!(
        found(&["gpt-6-sol", "gpt-6-luna"]).as_deref(),
        Some("gpt-6-luna")
    );
    assert_eq!(found(&["gemini-4-neon"]), None);
    for provider in Provider::ALL {
        if let Some(id) = provider.small_model() {
            assert_eq!(found(&["gemini-4-neon", id]).as_deref(), Some(id));
        }
    }
}
