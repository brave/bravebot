//! Reading a one-shot invocation off the command line, before anything runs.
//!
//! Everything here reads the person's own arguments, never content.

use crate::continued;
use crate::flags::{OTHER_STARTS, TASK_FLAGS, flag_named, is_a_value};
use bravebot_agent::Mode;
use bravebot_agent::recipe;
use bravebot_agent::turn::{MAX_TOOL_ROUNDS, RunLimits, SystemPrompts};
use bravebot_i18n::t;

/// The prompt `-i` opens a session on and the model and level named after it, or why the words after
/// it give none.
///
/// One argument, taken as written: a prompt a script assembled holds newlines, and joining words as
/// `--bg` does would flatten them. A missing or blank prompt is refused, for the reason a blank
/// `--model` is: a script whose variable expanded to nothing asked for a task. So is one opening
/// with `-` and holding no whitespace, which is the next flag. `--model` and `--effort` may follow it,
/// read as a one-shot run reads them, and the ones typed before `-i` have been moved here by
/// [`crate::flags::put_interactive_first`]. Anything else after the prompt is refused by name
/// rather than ignored, because the other options that describe a task are a one-shot run's, and a
/// session that dropped `--file` would run without a file the line asked for.
pub(crate) fn prompt_to_open_on(
    words: &[String],
) -> Result<(String, bravebot_tui::app::AskedFor), String> {
    let prompt = match words.first() {
        Some(prompt) if is_a_value(prompt) => prompt.clone(),
        _ => return Err(t!(cli_interactive_needs_a_prompt).to_string()),
    };
    let mut named = bravebot_tui::app::AskedFor::default();
    let mut index = 1;
    while let Some(word) = words.get(index) {
        match word.as_str() {
            "--model" => named.model = Some(model_name(words.get(index + 1))?),
            "--effort" => named.effort = Some(effort_level(words.get(index + 1))?),
            after => {
                return Err(t!(cli_interactive_takes_nothing_else, argument = after));
            }
        }
        index += 2;
    }
    Ok((prompt, named))
}

/// What a one-shot invocation asked for, before anything runs.
#[derive(Debug)]
pub(crate) struct Invocation {
    pub(crate) prompt: String,
    /// The stored recipe the line named with `--recipe`, with its input values. `prompt` is then
    /// its name and those values, and `mode` is manifest.
    pub(crate) recipe: Option<recipe::Request>,
    pub(crate) files: Vec<String>,
    /// The past sessions of this directory named with `--session-ref`, by id (NAME-10).
    pub(crate) session_refs: Vec<String>,
    pub(crate) mode: Mode,
    /// The model the command line named. `None` leaves the configured one in force rather than
    /// standing for a model of its own.
    pub(crate) model: Option<String>,
    /// The model the command line named as the planner's advisor. `None` leaves it to the
    /// `advisorModel` setting.
    pub(crate) advisor: Option<String>,
    /// The model the command line named for processors to run on, as it was written. `None` leaves
    /// it to the `processorModel` setting.
    pub(crate) processor_model: Option<String>,
    /// The level the command line named, which outranks the saved pick and every settings file for
    /// this run alone. `None` leaves those to answer.
    pub(crate) effort: Option<bravebot_session::store::Effort>,
    /// Directories outside the working one that this run may reach into.
    pub(crate) directories: Vec<String>,
    /// Whether the person typed `--trust-workspace`, which gives this run the map a yes to the
    /// startup question writes (TRUST-26).
    pub(crate) trust_workspace: bool,
    pub(crate) trace: bool,
    pub(crate) print: bool,
    /// Whether stdout carries the result object rather than the prose reply.
    pub(crate) json: bool,
    /// Whether stdout also carries an event line for each call, refusal and request as it
    /// finishes, ahead of the result object (CLI-24).
    pub(crate) stream: bool,
    /// The earlier session this run carries on (CLI-25).
    pub(crate) resume: Option<continued::Resume>,
    /// The file holding the JSON Schema the reply must match (CLI-28).
    pub(crate) output_schema: Option<String>,
    /// Whether `--output-repair 1` asked for the one repair request (CLI-48).
    pub(crate) output_repair: bool,
    /// Each `--answer-shape name=path`: a delegate definition's name and the file holding the
    /// answer shape the person declares for it (CLI-45).
    pub(crate) answer_shapes: Vec<(String, String)>,
    /// `--organization <name>`: the entry of the `organizations` setting this run is held to
    /// (CLI-49).
    pub(crate) organization: Option<String>,
    /// The condition the run works towards until a judge says it holds (CLI-35).
    pub(crate) goal: Option<String>,
    /// Whether stdin carries lines that start turns, steer them and answer their questions
    /// (CLI-36).
    pub(crate) input_lines: bool,
    /// Whether the person typed `--trust-input-lines`, which makes those lines their own words
    /// where otherwise they are a program's (CLI-36).
    pub(crate) trust_input_lines: bool,
    /// Whether the person typed `--approve-input-lines`, which lets the program sending those
    /// lines approve or decline one write, run or fetch after it is shown what the call is
    /// (CLI-36).
    pub(crate) approve_input_lines: bool,
    /// The limits the command line gave the run, which end it where they are reached (CLI-38).
    pub(crate) limits: RunLimits,
    /// The key `--idempotency-key` gave, which a later run with the same request is answered
    /// from (CLI-47).
    pub(crate) idempotency_key: Option<String>,
}

/// The whole number after `--max-rounds`, `--max-tokens` or `--max-seconds`, or `None` where the word is anything
/// else (CLI-38).
///
/// Digits and nothing else, so a sign, a fraction, an exponent or a space is refused as the
/// mistake in a value a script computed that it is. Zero is refused as well, rather than read as no
/// limit: a limit of nothing would stop the run before its first request, and a script that means
/// no limit leaves the flag off.
pub(crate) fn limit_count(next: Option<&String>) -> Option<u64> {
    next.filter(|word| !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|word| word.parse::<u64>().ok())
        .filter(|count| *count > 0)
}

/// The name after `--model`, for a one-shot run and for the session `-i` opens.
///
/// A blank name is refused rather than read as no choice. A stored one is allowed to be blank, where
/// it means the file holds nothing and the configured model answers, but a script that computed an
/// empty variable asked for a model and would otherwise be given whatever was configured without
/// being told.
pub(crate) fn model_name(next: Option<&String>) -> Result<String, String> {
    match next.map(|name| name.trim()) {
        Some(name) if !name.is_empty() => Ok(name.to_string()),
        _ => Err(t!(cli_model_needs_a_name).to_string()),
    }
}

/// The level after `--effort`, for a one-shot run and for the session `-i` opens.
///
/// Refused unless it is a level, for the reason a blank `--model` is, and for a stronger one: a model
/// name the service does not know is substituted and reported, where a word that is no level would be
/// dropped without a word and the run sent at another level.
pub(crate) fn effort_level(
    next: Option<&String>,
) -> Result<bravebot_session::store::Effort, String> {
    match next.and_then(|word| bravebot_session::store::Effort::named(word)) {
        Some(level) => Ok(level),
        None => {
            let levels: Vec<&str> = bravebot_session::store::Effort::ALL
                .iter()
                .map(|level| level.as_str())
                .collect();
            Err(t!(cli_effort_needs_a_level, levels = levels.join(", ")))
        }
    }
}

/// What `--bg` takes before its prompt: the model and level the person named, and the words that
/// are left, which are the prompt (BG-2).
///
/// Only the words at the start are read, as a pair each: `--model <name>` and `--effort <level>`,
/// checked as `-i` checks them. Reading stops at the first word that is neither, so a prompt that
/// mentions the flags as part of one sentence, or one that follows the pair, is never read for
/// them, and the value of an option is never taken as the prompt. Options after the prompt are not
/// read here. Everything comes from the person's own arguments, never from content.
pub(crate) fn background_choice(
    words: &[String],
) -> Result<(bravebot_session::jobs::LaunchChoice, &[String]), String> {
    let mut choice = bravebot_session::jobs::LaunchChoice::default();
    let mut index = 0;
    while let Some(word) = words.get(index) {
        let value = words.get(index + 1);
        match word.as_str() {
            // The next flag is no name: `--bg --model --effort high "p"` names no model.
            "--model" => choice.model = Some(model_name(value.filter(|v| is_a_value(v)))?),
            "--effort" => choice.effort = Some(effort_level(value)?),
            _ => break,
        }
        index += 2;
    }
    Ok((choice, &words[index..]))
}

/// Parse `<prompt> [--file path]... [--add-dir path]... [--mode name] [--model name]
/// [--processor-model name] [--effort level] [--trace] [--json] [-p]`, or in place of the prompt
/// `--recipe name [input=value]...`.
pub(crate) fn parse_invocation(args: &[String]) -> Result<Invocation, String> {
    let mut prompt = String::new();
    let mut files = Vec::new();
    let mut session_refs: Vec<String> = Vec::new();
    let mut mode = Mode::default();
    let mut mode_named = false;
    let mut recipe_name: Option<String> = None;
    // The words after the first one that is no flag or flag's value. A run of a recipe takes its
    // inputs from them, and every other run refuses the first.
    let mut further = Vec::new();
    let mut model = None;
    let mut advisor = None;
    let mut processor_model = None;
    let mut effort = None;
    let mut directories = Vec::new();
    let mut trust_workspace = false;
    let mut trace = false;
    let mut print = false;
    let mut json = false;
    let mut stream = false;
    let mut resume = None;
    let mut output_schema = None;
    let mut output_repair = false;
    let mut answer_shapes = Vec::new();
    let mut organization = None;
    let mut goal = None;
    let mut input_lines = false;
    let mut trust_input_lines = false;
    let mut approve_input_lines = false;
    let mut limits = RunLimits::default();
    // The first flag met that `-i` does not take before it, for the refusal that names it.
    let mut not_before_interactive: Option<&str> = None;
    let mut idempotency_key = None;
    let mut index = 0;

    while index < args.len() {
        let word = args[index].as_str();
        if not_before_interactive.is_none()
            && word.starts_with('-')
            && !is_a_value(word)
            && !matches!(word, "--model" | "--effort" | "-i" | "--interactive")
        {
            not_before_interactive = Some(word);
        }
        match word {
            "--mode" => match args.get(index + 1).map(|name| name.parse::<Mode>()) {
                Some(Ok(chosen)) => {
                    mode = chosen;
                    mode_named = true;
                    index += 2;
                }
                Some(Err(complaint)) => return Err(complaint),
                None => {
                    return Err(t!(cli_mode_needs_a_name, names = Mode::NAMES.join(", ")));
                }
            },
            // A second one is refused rather than replacing the first, which would run a plan the
            // line does not lead a reader to expect.
            "--recipe" if recipe_name.is_none() => match args.get(index + 1) {
                Some(name) if is_a_value(name) => {
                    recipe_name = Some(name.clone());
                    index += 2;
                }
                _ => return Err(t!(cli_recipe_needs_a_name).to_string()),
            },
            "--recipe" => return Err(t!(cli_unexpected_argument, argument = "--recipe")),
            "--model" => {
                model = Some(model_name(args.get(index + 1))?);
                index += 2;
            }
            // Refused when blank for the reason `--model` is: a script that computed an empty
            // variable asked for an advisor and would otherwise run without one, untold.
            "--advisor" => match args.get(index + 1).map(|name| name.trim()) {
                Some(name) if !name.is_empty() => {
                    advisor = Some(name.to_string());
                    index += 2;
                }
                _ => return Err(t!(cli_advisor_needs_a_name).to_string()),
            },
            // Refused when blank for the reason `--advisor` is: a script whose variable expanded to
            // nothing asked for a cheaper model and would otherwise run processors on the dear one.
            "--processor-model" => match args.get(index + 1).map(|name| name.trim()) {
                Some(name) if !name.is_empty() => {
                    processor_model = Some(name.to_string());
                    index += 2;
                }
                _ => return Err(t!(cli_processor_model_needs_a_name).to_string()),
            },
            "--effort" => {
                effort = Some(effort_level(args.get(index + 1))?);
                index += 2;
            }
            "--file" => match args.get(index + 1) {
                Some(path) => {
                    files.push(path.clone());
                    index += 2;
                }
                None => return Err(t!(cli_file_needs_a_path).to_string()),
            },
            "--session-ref" => match args.get(index + 1).map(|id| id.trim()) {
                Some(id) if !id.is_empty() => {
                    // Naming one twice is naming it once, as on a line with the mention twice.
                    if !session_refs.iter().any(|seen| seen == id) {
                        session_refs.push(id.to_string());
                    }
                    index += 2;
                }
                _ => return Err(t!(cli_session_ref_needs_an_id).to_string()),
            },
            // Repeatable, since reaching one sibling checkout is no more natural than reaching
            // two, and a flag that could only be given once would be a rule about typing.
            "--add-dir" => match args.get(index + 1).map(|path| path.trim()) {
                Some(path) if !path.is_empty() => {
                    directories.push(path.to_string());
                    index += 2;
                }
                _ => return Err(t!(cli_add_dir_needs_a_path).to_string()),
            },
            // Repeats are one flag, as with `--incognito`: asking twice for what is already so is
            // no mistake worth refusing a run over.
            "--trust-workspace" => {
                trust_workspace = true;
                index += 1;
            }
            "--trace" => {
                trace = true;
                index += 1;
            }
            // A task carrying on an earlier session. The id is refused when it is missing or is
            // the next flag, for the reason a blank `--model` is: the run would otherwise look for
            // a session called `-p`, or carry on none.
            "--resume" | "-r" => match args.get(index + 1) {
                Some(id) if !id.trim().is_empty() && !id.starts_with('-') => {
                    resume = Some(continued::Resume::Id(id.clone()));
                    index += 2;
                }
                _ => return Err(t!(cli_resume_needs_an_id).to_string()),
            },
            "--continue" | "-c" => {
                resume = Some(continued::Resume::Latest);
                index += 1;
            }
            // Refused when blank for the reason `--model` is: a script that computed an empty
            // variable asked for a shape and would otherwise get free prose, untold.
            "--output-schema" => match args.get(index + 1).map(|path| path.trim()) {
                Some(path) if !path.is_empty() => {
                    output_schema = Some(path.to_string());
                    index += 2;
                }
                _ => return Err(t!(cli_output_schema_needs_a_path).to_string()),
            },
            // None or one, and nothing else: the most repair requests a reply can get is fixed
            // here, before anything is read (CLI-48).
            "--output-repair" => match args.get(index + 1).map(|count| count.trim()) {
                Some(count @ ("0" | "1")) => {
                    output_repair = count == "1";
                    index += 2;
                }
                _ => return Err(t!(cli_output_repair_needs_a_count).to_string()),
            },
            "--organization" => match args.get(index + 1) {
                Some(name) if !name.trim().is_empty() && !name.starts_with('-') => {
                    organization = Some(name.trim().to_string());
                    index += 2;
                }
                _ => return Err(t!(cli_organization_needs_a_name).to_string()),
            },
            // Refused unless it is a name, `=` and a path, both non-blank, for the reason a blank
            // `--output-schema` is: a script that computed an empty variable asked for a shape and
            // would otherwise get a delegate whose whole report reaches the planner, untold.
            "--answer-shape" => match args
                .get(index + 1)
                .and_then(|value| value.split_once('='))
                .map(|(name, path)| (name.trim(), path.trim()))
            {
                Some((name, path)) if !name.is_empty() && !path.is_empty() => {
                    answer_shapes.push((name.to_string(), path.to_string()));
                    index += 2;
                }
                _ => return Err(t!(cli_answer_shape_needs_a_value).to_string()),
            },
            // Refused when blank or when it is the next flag, as the words of `--system-prompt` are:
            // a script that computed an empty variable asked for a condition and would otherwise
            // run once untold, or take the flag after it for the condition and lose that flag.
            "--goal" => match args.get(index + 1).filter(|text| is_a_value(text)) {
                Some(condition) => {
                    goal = Some(condition.trim().to_string());
                    index += 2;
                }
                None => return Err(t!(cli_goal_needs_a_condition).to_string()),
            },
            // Refused unless it is a whole number of rounds below the built-in bound, for the reason
            // a word that is no level is refused by `--effort`: a script that computed a bad value
            // asked for a cap and would otherwise run without one, untold. At the built-in bound
            // or above it the run is cut off there by that bound, which takes its tools away and
            // has it answer, so the status a script reads is 0 and not this one.
            "--max-rounds" => {
                let rounds = limit_count(args.get(index + 1))
                    .and_then(|count| usize::try_from(count).ok())
                    .filter(|count| *count < MAX_TOOL_ROUNDS);
                limits.rounds =
                    Some(rounds.ok_or_else(|| {
                        t!(cli_max_rounds_needs_a_count, most = MAX_TOOL_ROUNDS - 1)
                    })?);
                index += 2;
            }
            "--max-tokens" => {
                limits.tokens = Some(
                    limit_count(args.get(index + 1))
                        .ok_or_else(|| t!(cli_max_tokens_needs_a_count).to_string())?,
                );
                index += 2;
            }
            // Refused when blank or when it is the next flag: a script that computed an empty
            // variable asked for a retry that runs once, and would otherwise run every time.
            "--idempotency-key" => match args.get(index + 1).filter(|text| is_a_value(text)) {
                Some(key) => {
                    idempotency_key = Some(key.clone());
                    index += 2;
                }
                None => return Err(t!(cli_idempotency_key_needs_a_value).to_string()),
            },
            "--max-seconds" => {
                limits.seconds = Some(
                    limit_count(args.get(index + 1))
                        .ok_or_else(|| t!(cli_max_seconds_needs_a_count).to_string())?,
                );
                index += 2;
            }
            "--json" => {
                json = true;
                index += 1;
            }
            // The result object is still the last line, so the stream is a form of `--json`.
            "--json-stream" => {
                json = true;
                stream = true;
                index += 1;
            }
            // `lines` is the one format, and the word is checked rather than assumed so a second
            // format can be added without changing what a script that names this one does. The
            // lines are answered on the stream, so a run that reads them is a `--json-stream` run.
            "--input-format" => match args.get(index + 1).map(String::as_str) {
                Some("lines") => {
                    input_lines = true;
                    json = true;
                    stream = true;
                    index += 2;
                }
                _ => return Err(t!(cli_input_format_unknown).to_string()),
            },
            "--trust-input-lines" => {
                trust_input_lines = true;
                index += 1;
            }
            "--approve-input-lines" => {
                approve_input_lines = true;
                index += 1;
            }
            "-p" | "--print" => {
                print = true;
                index += 1;
            }
            // Reached only behind a task or one of its flags, since a `-i` that leads, `--model` and
            // `--effort` apart, opens a session instead. Taken as the prompt, `bravebot -p -i` would
            // run the task `-i` with nobody watching.
            "-i" | "--interactive" => {
                return Err(match not_before_interactive {
                    Some(flag) if TASK_FLAGS.contains(&flag) => {
                        t!(cli_interactive_not_after, flag = flag)
                    }
                    Some(flag) if OTHER_STARTS.contains(&flag) || flag == "--bg" => {
                        t!(cli_interactive_not_with_another_start, flag = flag)
                    }
                    Some(flag) => t!(cli_unknown_option, flag = flag),
                    None => t!(cli_interactive_not_with_a_task).to_string(),
                });
            }
            other if prompt.is_empty() => {
                prompt = other.to_string();
                index += 1;
            }
            other => {
                further.push(other.to_string());
                index += 1;
            }
        }
    }

    let recipe = match recipe_name {
        None => {
            if let Some(other) = further.first() {
                return Err(t!(cli_unexpected_argument, argument = other.as_str()));
            }
            None
        }
        // The inputs are the person's words on this line and nothing else: no pipe and no file
        // reaches them (RECIPE-7).
        Some(name) => {
            if mode_named && mode != Mode::Manifest {
                return Err(t!(cli_recipe_is_a_manifest_run).to_string());
            }
            // A recipe asks no planner, so an attached file or session would be read and reach
            // nothing.
            let attached = (!files.is_empty())
                .then_some("--file")
                .or_else(|| (!session_refs.is_empty()).then_some("--session-ref"));
            if let Some(flag) = attached {
                return Err(t!(cli_not_with_a_recipe, flag = flag));
            }
            mode = Mode::Manifest;
            let words: Vec<String> = std::iter::once(std::mem::take(&mut prompt))
                .filter(|word| !word.is_empty())
                .chain(further)
                .collect();
            let request =
                recipe::Request::parse(&name, &words).map_err(|refused| refused.to_string())?;
            prompt = request.line();
            Some(request)
        }
    };

    Ok(Invocation {
        recipe,
        prompt,
        files,
        session_refs,
        mode,
        model,
        advisor,
        processor_model,
        effort,
        directories,
        trust_workspace,
        trace,
        print,
        json,
        stream,
        resume,
        output_schema,
        output_repair,
        answer_shapes,
        organization,
        goal,
        input_lines,
        trust_input_lines,
        approve_input_lines,
        limits,
        idempotency_key,
    })
}

/// Which of the flags a manifest run cannot take were given: the ones read only for whether they
/// are present.
#[derive(Clone, Copy, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each field is one flag's presence, and naming them is what replaces four positional booleans"
)]
pub(crate) struct Given {
    pub(crate) agent: bool,
    pub(crate) agents: bool,
    pub(crate) advisor: bool,
    pub(crate) output_schema: bool,
    pub(crate) answer_shapes: bool,
    pub(crate) organization: bool,
    pub(crate) goal: bool,
}

/// The sentence refusing `--organization` beside a flag that would leave part of its run unmeasured
/// (CLI-49): `--goal`, whose judge is asked outside the turn the record covers,
/// `--output-repair 1`, whose request is made after that turn, and `--input-format lines`, which
/// runs more than one turn.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each parameter is one flag's presence, named at the one call site"
)]
pub(crate) fn organization_conflict(
    organization: bool,
    goal: bool,
    output_repair: bool,
    input_lines: bool,
) -> Option<String> {
    if !organization {
        return None;
    }
    [
        (goal, "--goal"),
        (output_repair, "--output-repair 1"),
        (input_lines, "--input-format lines"),
    ]
    .into_iter()
    .find(|(given, _)| *given)
    .map(|(_, flag)| t!(cli_organization_not_with, flag = flag))
}

/// The sentence refusing `--organization` for a run that works under the definition `agent`,
/// whether `--agent`, the `agent` setting or the record it continues named it (CLI-49). That
/// definition is the run itself and not one of its delegates, so the organization would not describe
/// what ran.
pub(crate) fn organization_beside_a_definition(
    organization: bool,
    agent: Option<&str>,
) -> Option<String> {
    let name = agent.filter(|_| organization)?;
    Some(t!(cli_organization_not_under_a_definition, name = name))
}

/// The organization `name` selects from the person's settings, or the sentence refusing the run: a
/// name a record cannot hold, no entry goes by that name, or the entry cannot be used (CLI-49).
pub(crate) fn chosen_organization(
    organizations: &std::collections::BTreeMap<String, Option<bravebot_config::Organization>>,
    name: &str,
) -> Result<bravebot_config::Organization, String> {
    // The record is read back under the rule every word of a confirmation passes, and a name that
    // rule refuses would be written and then read as no organization (DELEGATE-83).
    if bravebot_session::recorded::word(name).is_none() {
        let most = bravebot_session::recorded::LONGEST_WORD;
        return Err(t!(cli_organization_name_unrecordable, most = most));
    }
    match organizations.get(name) {
        Some(Some(organization)) => Ok(organization.clone()),
        Some(None) => Err(t!(cli_organization_unusable, name = name)),
        None => Err(t!(cli_organization_unknown, name = name)),
    }
}

/// The first of the flags a manifest run cannot take that this invocation gave, as the sentence that
/// refuses it, in the order the checks run: agent, advisor, output schema, answer shapes,
/// organization, goal, tools, system prompts, resume. `None` for any other mode.
pub(crate) fn manifest_conflict(
    mode: Mode,
    given: Given,
    prompts: &SystemPrompts,
    resume: Option<&continued::Resume>,
) -> Option<String> {
    if mode != Mode::Manifest {
        return None;
    }
    // A manifest run's plan is written by the planner before any step runs, and an addressed
    // definition is matched a turn at a time by the turn's own kernel, so the name would be taken
    // and nothing would be addressed to it.
    if given.agent {
        return Some(t!(cli_agent_not_with_a_manifest).to_string());
    }
    // A definition given on the command line could be neither addressed nor spawned by a plan.
    if given.agents {
        return Some(t!(cli_agents_not_with_a_manifest).to_string());
    }
    // A manifest run's steps are run from the plan, not chosen by a planner that could ask, so an
    // advisor would be named and never consulted.
    if given.advisor {
        return Some(t!(cli_advisor_not_with_a_manifest).to_string());
    }
    // A manifest run has a reply per step and none for the run, so there is no one reply to hold to
    // a schema.
    if given.output_schema {
        return Some(t!(cli_output_schema_not_with_a_manifest).to_string());
    }
    // A manifest run is not given a definition's name by the command line, as `--agent` is refused,
    // so a shape declared for a definition's answer would be taken and hold nothing (CLI-45).
    if given.answer_shapes {
        return Some(t!(cli_answer_shape_not_with_a_manifest).to_string());
    }
    // A manifest run is planned once and starts no delegate from the set an organization narrows,
    // so the run would be recorded as an organization it was not (CLI-49).
    if given.organization {
        return Some(t!(cli_organization_not_with_a_manifest).to_string());
    }
    // A manifest run is planned once and run from the plan, so there is no conversation to send
    // the work back into when a judge says the condition is not met.
    if given.goal {
        return Some(t!(cli_goal_not_with_a_manifest).to_string());
    }
    // A manifest run's steps are planned and run from the plan, not chosen from a list of tools, so
    // the flags would be taken and limit nothing.
    if !bravebot_core::tool_set::settled().is_none() {
        return Some(t!(cli_tools_not_with_a_manifest).to_string());
    }
    // Neither reaches the planner of a manifest run, which is given no standing instructions from
    // the command line, and words a run would drop are refused instead (CLI-19).
    if let Some(flag) = flag_named(prompts) {
        return Some(t!(cli_system_prompt_not_with_a_manifest, flag = flag));
    }
    // A manifest run has no conversation to carry a recorded one into.
    resume.map(|asked| {
        let flag = match asked {
            continued::Resume::Id(_) => "--resume",
            continued::Resume::Latest => "--continue",
        };
        t!(cli_resume_not_with_a_manifest, flag = flag)
    })
}

/// Why `--input-format lines`, `--trust-input-lines` or `--approve-input-lines` cannot go with the
/// rest of the command line, as the sentence that refuses it, or `None` where nothing is wrong
/// (CLI-36).
pub(crate) fn input_lines_conflict(
    input_lines: bool,
    trust_input_lines: bool,
    approve_input_lines: bool,
    mode: Mode,
) -> Option<String> {
    if !input_lines {
        return trust_input_lines
            .then(|| t!(cli_trust_input_lines_needs_lines).to_string())
            .or_else(|| {
                approve_input_lines.then(|| t!(cli_approve_input_lines_needs_lines).to_string())
            });
    }
    (mode == Mode::Manifest).then(|| t!(cli_input_lines_not_with_a_manifest).to_string())
}

/// Why `--approve-input-lines` cannot go with the permission flag the command line also gave, as
/// the sentence that refuses it, or `None` where it gave none (CLI-1, CLI-36).
///
/// The flag answers the write, run and fetch questions of a run for the program sending the lines,
/// one call at a time. Each of the others answers them all, so a line that gave two does not say
/// which its author meant, and the pairs are refused as the permission flags are refused in pairs.
/// `bypass_flag` names the one typed where `skip_permissions` is set.
pub(crate) fn approve_input_lines_conflict(
    approve_input_lines: bool,
    skip_permissions: bool,
    bypass_flag: &'static str,
    starts_in: Option<bravebot_agent::PermissionMode>,
) -> Option<String> {
    if !approve_input_lines {
        return None;
    }
    if skip_permissions {
        return Some(t!(cli_approve_input_lines_not_with, flag = bypass_flag));
    }
    match starts_in {
        Some(bravebot_agent::PermissionMode::Auto) => {
            Some(t!(cli_approve_input_lines_not_with, flag = "--auto"))
        }
        Some(_) => Some(t!(
            cli_approve_input_lines_not_with,
            flag = "--accept-edits"
        )),
        None => None,
    }
}

/// The sentence that refuses a run limit given to a manifest run, which plans before it makes any
/// round of tool calls and has none to count (CLI-38). `None` for a turn, and for a run given none.
///
/// Refused by name rather than taken and ignored: a script that capped a run and was given one
/// with no cap would pay for the cost it asked to bound.
pub(crate) fn limit_not_with_a_manifest(mode: Mode, limits: RunLimits) -> Option<String> {
    let flag = limit_flag(limits)?;
    (mode == Mode::Manifest).then(|| t!(cli_limit_not_with_a_manifest, flag = flag))
}

/// The sentence that refuses a run limit given with `--goal`, whose rounds are each a turn that
/// counts a limit from nothing, so a limit would bound each round and not the run (CLI-38).
/// `None` for a run with no goal, and for a run given no limit.
///
/// Refused by name for the reason a manifest run is: a script that capped a run would be given one
/// that spends the cap in every round, up to eleven times over.
pub(crate) fn limit_not_with_a_goal(has_goal: bool, limits: RunLimits) -> Option<String> {
    let flag = limit_flag(limits)?;
    has_goal.then(|| t!(cli_limit_not_with_a_goal, flag = flag))
}

/// The flag that gave the run a limit, in the order `--max-rounds`, `--max-tokens`, `--max-seconds`
/// where it gave several
/// (CLI-38). `None` for a run given none.
pub(crate) fn limit_flag(limits: RunLimits) -> Option<&'static str> {
    match limits {
        RunLimits {
            rounds: Some(_), ..
        } => Some("--max-rounds"),
        RunLimits {
            tokens: Some(_), ..
        } => Some("--max-tokens"),
        RunLimits {
            seconds: Some(_), ..
        } => Some("--max-seconds"),
        _ => None,
    }
}
