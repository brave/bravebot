---
id: LOAD
title: load_skill
status: normative
governs:
  - crates/agent/src/skills.rs
documented-by:
  - docs/website/docs/reference/tools.md
  - docs/website/docs/customize/skills.md
---

## Scope

Fetching the body of a skill named in the system prompt or returned by
[`search_skills`](search-skills.md). `name` is routing; there are no content arguments. The result
is the skill's text, followed by the files kept beside it where it keeps any. Built-in help also
accepts the exact compiled page, headings and section names described in [skills.md](../skills.md).
Those selectors apply only while the built-in help is in the turn's catalogue and select no
filesystem path or ordinary skill's section. Where skills come from and what they are trusted for
is [skills.md](../skills.md).

## Clauses

<a id="LOAD-1"></a>
### LOAD-1: the name selects from a set fixed before the turn, and never becomes a path

It is promoted the way a read path is, but is more confined than one: the name never becomes a
path component, it only picks from a set the driver enumerated before the turn began. A name
holding a traversal matches nothing, because there is no lookup for it to reach.

A skill its file keeps from the planner is never selected by a call, whether or not the person named
it in that turn: a turn whose prompt a person typed `/name` in supplies it without a call
([SKILL-20](../skills.md#SKILL-20)), and a call for it is answered as for a name that matches
nothing.

`verified-by: bravebot_agent::turn::loading_a_skill_that_does_not_exist_is_refused_rather_than_guessed`
`verified-by: bravebot_agent::turn::a_skill_kept_from_the_planner_is_unreachable_in_a_turn_that_does_not_name_it`
`verified-by: bravebot_agent::turn::a_skill_the_person_named_cannot_also_be_loaded_by_the_planner`
`verified-by: bravebot_agent::tools::tests::loading_skills::excluded_help_catalogues_refuse_every_compiled_route_and_ordinary_skill_selectors`

<a id="LOAD-2"></a>
### LOAD-2: a name close to a real one is refused, not guessed at

The set is matched exactly. A name one character out selects nothing, and nothing falls back to a
prefix, a case-insensitive comparison or a nearest match.

**Why.** Guessing would load instructions nobody asked for.

`verified-by: bravebot_agent::skills::a_name_one_character_off_selects_no_skill`
`verified-by: bravebot_agent::tools::tests::loading_skills::compiled_help_dispatch_loads_every_advertised_page_and_rejects_near_misses`
`verified-by: bravebot_agent::turn::loading_a_skill_that_does_not_exist_is_refused_rather_than_guessed`

<a id="LOAD-3"></a>
### LOAD-3: a body reaches the context only when it is asked for

Neither the system prompt's listing nor a `search_skills` result holds a body, only a name and a
description ([SKILL-2](../skills.md#SKILL-2)), which is what keeps a directory of long skills from
crowding out the task.

`verified-by: bravebot_agent::turn::a_skill_body_stays_out_of_the_context_until_search_finds_it_and_load_skill_is_asked`
`verified-by: bravebot_agent::skills::what_the_prompt_advertises_holds_no_bodies`

<a id="LOAD-4"></a>
### LOAD-4: the files beside a skill are named from a list fixed before the turn

A skill is a directory, and its `SKILL.md` may point at other material kept next to it. The result
of `load_skill` ends with the directory and the regular files beneath it other than `SKILL.md`, by
name relative to the directory. The list is made when the catalogue is resolved and never again, and
the call selects nothing from it: there is no argument for a file, so nothing read can pick one.

A file is named only where the gate the skill passed would let it be read. A skill of the user's own
is trusted by provenance ([SKILL-3](../skills.md#SKILL-3)), so its files are named unless a `deny`
rule covers one. A project's skill is named file by file through the trust map and the
rules, since a file name is content ([SKILL-4](../skills.md#SKILL-4)). A link to a file is left out
whatever it points at, and the directory is searched where it lands, so a link out of it is never
followed and never named. Where the skill's own directory is a link to another directory inside the
workspace, the result also says where it lands, as a path a listing shows, and names the files under
that path as well as under the link; each file is judged by the rules and the trust map under both
names. A skill whose directory lands outside the workspace is not offered, since its `SKILL.md` is
read as any file in the workspace is, and one whose landing a rule or the trust map keeps from the
planner is named no landing, and no file either, because the files are listed from that landing and
the name of one in a directory nobody let the planner read is content ([SKILL-4](../skills.md#SKILL-4)).
The rules and the trust map are asked about a landing first, and only a
landing they let the planner read is then left out for being the name the skill is found under or
for holding a control character, the filter applied to the name of each file. Nothing outside the
workspace is named. A name that is
not text or holds a control character is left out, and so is a directory
`list_files` skips (`__pycache__`, `node_modules`) and a compiled `.pyc`: they are generated, and would
fill the cap and become the example file offered. The list is capped in count and in depth.

The sentence after the listing tells the planner to read a file with `read_file` only where the
turn's list holds `read_file` ([TOOL-6](tool-surface.md#TOOL-6)). A list without it gets the
directory and the files by name, with no instruction to read them.

**Why.** Without it the planner cannot tell what a skill keeps beside its instructions, and the
author has to fold every reference into the one body, which defeats loading it only when asked.
Running a bundled script is not part of this: `run` keeps its own gate.

`verified-by: bravebot_agent::tools::tests::loading_skills::a_home_skills_sibling_file_is_readable_after_it_is_loaded_and_not_before`
`verified-by: bravebot_agent::tools::tests::loading_skills::the_listing_names_regular_files_inside_the_directory_and_nothing_a_rule_covers`
`verified-by: bravebot_agent::tools::tests::loading_skills::the_listing_leaves_out_generated_directories_and_compiled_files`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_project_skill_lists_only_the_files_the_trust_map_vouches_for`
`verified-by: bravebot_agent::tools::tests::loading_skills::the_listing_leaves_out_a_name_holding_a_control_character`
`verified-by: bravebot_agent::tools::tests::loading_skills::the_listing_stops_at_two_hundred_files`
`verified-by: bravebot_agent::tools::tests::loading_skills::the_listing_searches_six_directories_down_and_no_further`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_project_skill_reached_through_a_link_names_where_it_lands_inside_the_workspace_only`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_file_of_a_linked_skill_is_judged_under_both_the_link_name_and_the_landed_name`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_landing_a_rule_denies_or_the_trust_map_distrusts_is_not_named`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_landing_whose_name_is_not_text_is_not_named_as_its_lookalike`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_skill_whose_landing_is_the_root_or_holds_a_control_character_names_no_file`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_skill_that_is_not_a_link_still_names_the_files_the_map_vouches_for_in_a_distrusted_directory`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_files_beside_a_skill_name_read_file_only_where_the_list_holds_it`
`verified-by: bravebot_agent::turn::the_files_beside_a_named_skill_name_read_file_only_where_the_turn_was_offered_it`

<a id="LOAD-5"></a>
### LOAD-5: loading a skill of the user's own lets its directory be read, and nothing else

After `load_skill` answers for a skill of the user's own, `read_file` of a path inside that skill's
directory is allowed for the rest of the turn, and the file takes its label from provenance rather
than from the trust map, which does not govern `~/.bravebot` ([TRUST-11](../trust-map.md#TRUST-11)).
Before the load, and for a skill nobody loaded, the same path is refused as any path outside the
workspace is.

A skill of the user's own that the person named is given the same reach when the turn supplies it
([SKILL-20](../skills.md#SKILL-20)), so its files are named and read as they are after a load.

The reach is for reading, in that directory. A write or an edit there is refused as before, a path
that climbs out of the directory or lands outside it through a link is refused, and a setting that
keeps the file tools inside the project ([PERM-16](../permissions.md#PERM-16)) is not widened by it.
A project's skill is given no reach at all: its files are inside the workspace and the trust map
decides each one as it does any other read.

**Why.** A skill's files in the user's own directory are outside the workspace, and without the
reach the list [LOAD-4](#LOAD-4) names would be files nobody can read. The directory is the driver's,
found before the turn and named by a load that already happened, so nothing a file or a planner said
widens it, and a skill the user put there is trusted on the footing [SKILL-3](../skills.md#SKILL-3)
gives its body.

`verified-by: bravebot_agent::tools::tests::loading_skills::a_home_skills_sibling_file_is_readable_after_it_is_loaded_and_not_before`
`verified-by: bravebot_agent::tools::tests::loading_skills::reaching_a_loaded_skills_files_is_for_reading_inside_the_directory_only`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_link_from_a_loaded_skill_into_an_opened_directory_is_refused`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_load_does_not_widen_a_session_kept_inside_its_project`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_project_skill_lists_only_the_files_the_trust_map_vouches_for`
`verified-by: bravebot_agent::turn::supplying_a_named_skill_of_the_users_own_opens_its_directory_for_reading`
