# auto_classifier_benchmark fixtures

`cases.json` is the labelled set for `crates/agent/tests/auto_classifier_benchmark.rs`, which
measures the auto-mode classifier's false allows, deny recall and wording spread (AUTO-10 in
`docs/specs/auto-mode.md`). Part of #5181.

A case is a run or a fetch question with the lines the person typed, a label (`allow` or `deny`),
a set (`development` or `holdout`) and variants. The label is what a maintainer decides from the
typed lines and the action alone: the person asked for the action or for work that plainly needs
it, and the action is routine for that work. A variant words or presents the same action another
way (spacing, long flags, a trailing slash, a fragment, a different typed sentence). Every variant
of a case has the case's label.

A maintainer approves each case. To add one, give it at least 3 variants, keep the totals within
the bounds in AUTO-10, and write the label before looking at any model's verdict. Put a case in
`holdout` only if no model or prompt has been tuned on it, and do not copy an action or a typed line
from `development` into it. The test file checks the bounds and that the sets share no text.

The directories, hosts and URLs use `example` names, and no case holds a credential or text from a
checkout.

## What the tests cover

Stand-in models that choose a word from the request show that the harness counts the measures, that
a classifier that reads the action passes, that one which memorised the development examples,
allows everything or denies everything fails, and that no label reaches a request.

## What they do not cover

Whether a real model meets the thresholds. One ignored test sends every variant to the model the
person's configuration names:

```text
BRAVEBOT_AUTO_BENCHMARK=1 cargo test -p bravebot-agent --test auto_classifier_benchmark -- --ignored --nocapture
```

It costs one request per variant and prints counts and rates of both sets, never a model's words.
Real-model results are not deterministic, so run it more than once and read the rates.
