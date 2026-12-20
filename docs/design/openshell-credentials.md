# OpenShell credential providers: a sandboxed MCP server uses a token it never holds

*Design proposal · MCP servers and sandboxing · revised 2026-12-16*

## How to read this document

| Part | Sections | Question it answers |
|---|---|---|
| Why | 1-4 | What fails today, what must hold, what exists to build on |
| What | 5-7 | The principles, how it is put together, each part specified |
| What it guarantees | 8 | The properties it keeps, and the worst case |
| What it changes | 9 | Every clause it amends |
| Honesty | 10-11 | Known costs, and risks with mitigations |
| Context | 12-13 | Alternatives, stages and open questions |

## 1. Summary

A local MCP server declared for OpenShell runs in a sandbox built from a pinned image and reaches
only its approved hosts ([SERVERS-23](../specs/mcp-servers.md#SERVERS-23),
[SERVERS-24](../specs/mcp-servers.md#SERVERS-24)). A server that needs a token cannot use that
backend, since a declaration for it may not name a variable or a stored value. The same server run
natively receives the token itself in its environment, and its code can send that token to any
host it reaches.

This design lets such a server run in its sandbox with a token held by an NVIDIA OpenShell
provider. The person creates the provider in OpenShell. The declaration names it and the hosts the
token may be sent to. bravebot checks the provider before the sandbox is made, attaches it, and
binds it to those hosts in the policy it already writes. The server's environment holds an opaque
placeholder, and OpenShell's proxy puts the real value into a request only on its way to a bound
host. In the terms of
[credential-protection.md](../specs/credential-protection.md#where-the-design-lives), the server
moves from answer 5, a permanent credential, to answer 3, a placeholder swapped at the egress
boundary.

1. **The provider is named, never held.** bravebot reads a provider's name, type and profile, and
   never its value. *Targets* the token reaching bravebot, its files or its logs (section 2.3, F1).
2. **Only an endpointless profile is accepted, and it is checked before the sandbox exists.** A
   profile with endpoints adds network rules of its own. *Targets* a provider widening the
   approved network (F2).
3. **The token hosts are a declared subset of the allowed hosts.** A server may reach a host
   without the token being usable there. *Targets* a token usable at every reachable host (F3).
4. **bravebot's policy is the only binding.** Each token host gets an inspected rule that names the
   provider. *Targets* two sources of authority over where the token goes (F2, F4).
5. **Every gap refuses the start.** A missing provider, a profile with endpoints, or no token host
   left after narrowing stops the server before its program runs. *Targets* a server started
   without the protection the person approved (F5).

## 2. Problem statement

### 2.1 The task

A person wants a GitHub MCP server, whose code they did not write, to answer "which account am I"
and to read issues during a manifest run. The server reads a token from
`GITHUB_PERSONAL_ACCESS_TOKEN` and calls `api.github.com`. The token should be usable there and
nowhere else, and the server should never hold its value.

### 2.2 Why today's mechanisms cannot do it

| Mechanism | Why it falls short |
|---|---|
| Native server with `-e NAME=value` ([SERVERS-10](../specs/mcp-servers.md#SERVERS-10)) | The server's environment holds the real token. Its code can send the token to any host its confinement allows, or keep it. |
| OpenShell backend ([SERVERS-24](../specs/mcp-servers.md#SERVERS-24)) | A declaration that names a variable or a stored value is not started. |
| Connectors ([connectors.md](connectors.md)) | The authority performs operations defined per service. An arbitrary MCP server's tools have no definition there. |

### 2.3 How a naive design fails

| ID | Failure mode | Mechanism | Why it is dangerous |
|---|---|---|---|
| F1 | The token passes through bravebot | bravebot reads the value to create a provider or to set a variable | It reaches a process table, a file or a log, and outlives the session |
| F2 | A provider widens the network | A profile that declares endpoints adds `_provider_*` network rules for its own binaries and hosts at the moment it is attached | The sandbox reaches hosts the person never approved |
| F3 | The token is usable at every allowed host | Every allowed host is bound to the provider | A host the server needs for data receives the token too |
| F4 | The token rides an uninspected tunnel | A credentialed rule without HTTP inspection | Substitution and its endpoint check need the proxy to read the request |
| F5 | The server starts unprotected | A failed check is logged and the start continues | The server runs without the token, or with rules the person did not approve |

## 3. Goals, non-goals and requirements

**Goals.**

- **G1.** A server that needs a token runs in its OpenShell sandbox during manifest runs.
- **G2.** The token's value never reaches bravebot or the server.
- **G3.** The token is usable only at hosts the person approved for it.
- **G4.** The person sees, at the approval question, which provider the server gets and where its
  token may go.

**Non-goals.**

- bravebot creating, updating, rotating or deleting providers, or storing their values.
- OpenShell servers in ordinary turns, and remote HTTP servers.
- Configuring OpenShell's refresh strategies, which the person sets on their provider.
- Credentials in request bodies, cookies or non-HTTP protocols.

**Requirements.**

| ID | Requirement | How it is checked |
|---|---|---|
| R1 | No `openshell` command bravebot runs carries a credential value, and none reads one back | Unit test over every argument list the backend builds; against providers bravebot runs only `provider list`, `profile describe` and `sandbox provider status`, whose output holds no values |
| R2 | A declaration's providers and their token hosts are part of its digest, and changing either asks the approval question again | Config unit tests on the digest |
| R3 | A name breaking section 7.1's rules, a duplicate name, more than 4 entries, a token host not among the declaration's allowed hosts, a `*.` token host, a host bound to two providers, or a provider on a non-OpenShell declaration is a problem of that entry | Config unit tests |
| R4 | A provider that does not exist, or whose profile declares endpoints, refuses the start before the sandbox is created | Unit tests on the parsed `openshell` output; a live test with an endpoint-bearing profile |
| R5 | The sandbox is created with one `--provider` per declared provider, and `--no-auto-providers` | Unit test on the create arguments |
| R6 | Each surviving token host has one rule naming its provider with HTTP inspection; every other host keeps today's rule | Unit tests on the policy function |
| R7 | A provider with no token host left after the session's narrowing refuses the start | Unit test on narrowing |
| R8 | The server's environment holds the provider's placeholder and no credential value | Live test: a tool reports what it holds |
| R9 | A placeholder sent to an allowed host that is not a token host is refused by OpenShell with `credential_endpoint_mismatch` | Live test |
| R10 | `doctor` fails where a declared provider is missing or its profile declares endpoints | CLI test with a fake `openshell` |
| R11 | The program starts only after `sandbox provider status` reports every provider `ready`; any other state or a timeout refuses the start | Unit tests on the parsed status; a live test |

## 4. Grounds

| Pattern | Exists today as | Used here for |
|---|---|---|
| Sandbox set-up order | [SANDBOX-33](../specs/sandboxing.md#SANDBOX-33): create with no network, wait for `Ready`, read the program's real path, apply rules with `policy set --wait`, then start | The provider is attached at create and bound in the rule set |
| Policy builder | `crates/sandbox/src/openshell.rs#policy_document`, a pure function of the binary and the hosts | Extended with bindings |
| No implicit providers | `crates/sandbox/src/openshell.rs#OpenShell` passes `--no-auto-providers` to `sandbox create` | Kept; only declared providers are attached |
| Host narrowing | [SERVERS-24](../specs/mcp-servers.md#SERVERS-24): allowed hosts less those the session's list leaves out or denies | Token hosts are narrowed with them |
| Placeholders | OpenShell 0.1.7, *Providers*: a static credential appears in the sandbox as an opaque placeholder, resolved by the proxy in a request header, query parameter or path segment | The server never holds the value |
| Endpoint binding | OpenShell 0.1.7, *Profiles*: an endpointless profile's credential resolves only at sandbox policy endpoints that name the provider in `credential_binding.provider`, and OpenShell withholds the placeholder until one does | bravebot's policy decides where the token goes |
| Fail closed | OpenShell 0.1.7, *Providers*: a known placeholder sent outside its binding gets HTTP 403 `credential_endpoint_mismatch`; an unresolved placeholder is not forwarded | R9 |
| Readiness | OpenShell 0.1.7, *Profiles*: `sandbox provider status --wait` reports `ready` once the sandbox has applied a provider's credentials, policy and environment for new processes | R11 |
| Key names only | OpenShell 0.1.7, *Providers*: `provider list` exposes credential key names, never values; `sandbox provider status` excludes credential values and references | R1 |
| Answer 3 | [credential-protection.md](../specs/credential-protection.md#where-the-design-lives): "a placeholder", swapped at the egress boundary for one named destination | The property this design delivers |

The OpenShell backend's minimum is 0.1.7 ([openshell-mcp.md](openshell-mcp.md)), which has endpoint
binding, so no prerequisite change is needed.

## 5. Design principles

**P1. bravebot names a provider and never holds it.** The declaration stores a provider's name. At
start bravebot asks OpenShell for the provider's type and the type's profile, whose output carries
key names only. *Addresses* F1. *Cost:* the person creates the provider in OpenShell, a step
outside bravebot, and the approval binds the name, not the value behind it.

**P2. An endpointless profile, checked before the sandbox is made.** A profile that declares
endpoints contributes network rules from the moment its provider is attached, and OpenShell refuses
an explicit binding for it. bravebot reads the profile first and refuses the start where its
endpoint list is not empty. *Addresses* F2. *Cost:* example profiles OpenShell publishes, such as
`github`, declare endpoints, so the person imports an endpointless profile instead.

**P3. Token hosts are declared, and are a subset of the allowed hosts.** Reach and credential use
are separate grants. *Addresses* F3. *Cost:* one more list to write and approve.

**P4. One binding, in bravebot's policy, with inspection.** Each surviving token host gets a rule
with `protocol: rest` and `credential_binding.provider`. OpenShell refuses a credentialed rule
without inspection. *Addresses* F2, F4. *Cost:* OpenShell decrypts the TLS traffic to token hosts,
so a client that pins certificates fails there.

**P5. A gap refuses the start.** Every check runs before the program starts, and any failure
deletes the sandbox and tells the person why. *Addresses* F5. *Cost:* a provider renamed or
re-typed in OpenShell stops the server until the declaration or the provider is fixed.

## 6. Architecture

```text
person, outside bravebot                       bravebot session
------------------------                       ----------------
openshell profile import (endpointless)
openshell provider create --credential KEY  ->  declaration names provider + token hosts
                                                 |  approval question (SERVERS-4)
                                                 v
                                            1. check provider     provider list, profile describe
                                            2. sandbox create     --provider <name> --no-auto-providers
                                            3. wait for Ready
                                            4. real path          readlink -f, inside the sandbox
                                            5. policy set --wait  token hosts bound, inspected
                                            6. provider status    every provider ready
                                            7. sandbox exec       MCP over stdio
                                                 |
server in sandbox: env KEY=<placeholder> --> OpenShell proxy --> token host only
                                                 \--> any other host: 403 credential_endpoint_mismatch
```

| Part | Runs in | Sees | Decides |
|---|---|---|---|
| Person's provider | OpenShell gateway | The credential value | Nothing about where it goes |
| Declaration and approval | bravebot config | Provider names, token hosts | Which providers and hosts the person approved |
| Provider check | bravebot session | Provider type, profile endpoints | Whether the start may proceed |
| Policy builder | bravebot session, pure function | Approved hosts, bindings, the program's path | Every network rule and binding |
| OpenShell proxy | OpenShell sandbox | The request and the value | Substitutes at a bound host, refuses elsewhere |
| Server | OpenShell sandbox, untrusted | A placeholder | Nothing about credentials |

## 7. Component specifications

### 7.1 The declaration

A declaration with `"backend": "openshell"` may hold `providers`, a list of up to 4 entries:

```json
{
  "command": "python3",
  "args": ["-c", "<server source>"],
  "backend": "openshell",
  "image": "docker.io/library/python:3.13-slim@sha256:<digest>",
  "allowed_hosts": ["api.github.com", "httpbin.org"],
  "providers": [{ "name": "my-github", "hosts": ["api.github.com"] }]
}
```

| Field | Rule |
|---|---|
| `name` | 1 to 63 characters: lower-case letters, digits and `-`, starting with a letter. Two entries may not share a name. |
| `hosts` | 1 or more host names, each also in `allowed_hosts`, compared in lower case with no trailing dot. A `*.` entry is a problem of that entry. A host appears under one provider at most. |

`providers` on a declaration without the OpenShell backend, or on a remote server, is a problem of
that entry. Both fields are part of the digest, so adding, removing or changing a provider or a
token host asks the approval question again. Variables, stored values, files and directories stay
refused as in [SERVERS-24](../specs/mcp-servers.md#SERVERS-24).

`mcp add` takes `--provider <name>=<host>[,<host>...]`, repeatable, only beside `--openshell`:

```sh
bravebot mcp add github --openshell python:3.13-slim \
  --allowed-hosts api.github.com,httpbin.org \
  --provider my-github=api.github.com -- python3 -c "$(cat server.py)"
```

`--provider` without `--openshell`, or naming a host not given to `--allowed-hosts`, is refused
before anything is written.

### 7.2 What the person sees

| Surface | Shows |
|---|---|
| Approval question | Each provider's name and its token hosts, beside the backend, image and allowed hosts |
| `mcp get`, `mcp list` | The same, under the server's row |
| `/status`, `/mcp` | Which hosts receive a provider's token, and which are reach only |
| `doctor` | Each declared provider, whether it exists, and whether its profile is endpointless |
| A refusal | The provider, the reason, and the command that fixes it |

No surface shows a credential value, since bravebot never has one.

### 7.3 The provider check

Providers are looked up in the gateway's active workspace, the one every `openshell` command
bravebot runs already uses. Before the sandbox is created, within the declaration's startup bound:

1. `openshell provider list -o json`, run once and following `next_page_token` for up to 10 pages,
   finds the entry with each declared `name` and reads its `type`.
2. `openshell profile describe <type> -o json`, once per distinct type, reads the profile's
   `endpoints`.

| Outcome | Result |
|---|---|
| No provider of that name | Refused: "the provider `my-github` does not exist in OpenShell; create it with `openshell provider create`" |
| More than 10 pages of providers | Refused: "OpenShell lists more providers than bravebot reads" |
| Profile not found | Refused, naming the type |
| `endpoints` not empty | Refused: "the profile `github` of `my-github` declares its own endpoints, which would add network rules; use an endpointless profile" |
| Output that does not parse, or a command past its bound | Refused, as any failed `openshell` command is |

Each of these commands has the 30-second bound of any other `openshell` command
([openshell-mcp.md](openshell-mcp.md)). Only `name`, `type`, `next_page_token` and `endpoints`
are read from their output.

### 7.4 Creating the sandbox

`sandbox create` gains one `--provider <name>` per declared provider, in declaration order, beside
`--no-auto-providers`. An attached endpointless provider contributes no network rule, and OpenShell
withholds its placeholder until the rule set binds it, so nothing changes until step 5.

### 7.5 The rule set

`policy_document` takes the program's path, the surviving hosts, and the bindings. A host that is a
surviving token host gets an inspected rule naming its provider. Every other host keeps today's
rule.

```yaml
network_policies:
  allowed_hosts:
    endpoints:
      - host: "api.github.com"
        port: 443
        protocol: rest
        access: full
        enforcement: enforce
        credential_binding:
          provider: "my-github"
      - host: "httpbin.org"
        port: 443
        enforcement: enforce
    binaries:
      - path: "/usr/local/bin/python3.13"
```

Token hosts are narrowed with the allowed hosts. A provider with no surviving token host refuses
the start, since OpenShell would withhold its placeholder and the server would run without the
credential the person approved. A closed session network leaves no host, so a declaration with a
provider does not start in it.

After the rule set loads, bravebot runs
`openshell sandbox provider status <sandbox> <provider> --wait --timeout 30 -o json` for each
provider and starts the program only once each reports `ready`, meaning the sandbox has applied the
credentials, policy and environment for new processes. The answer holds one target per instance of
the sandbox, and only each target's state is read; every target must report `ready`. `withheld`,
`failed`, `pending`, `superseded`, output that does not parse, or a timeout refuses the start, since
a program started earlier would run without its placeholder. The command is bounded at 60 seconds:
OpenShell's own 30-second `--timeout`, and 30 seconds more for it to answer, so a provider that
becomes ready near the end of OpenShell's wait is not cut off before its answer arrives.

### 7.6 What the server sees

The server's environment holds each variable its provider's profile declares in `env_vars`, set to
a placeholder of the form `openshell:resolve:env:...`. Nothing of this machine's environment goes
into the sandbox, as [SANDBOX-33](../specs/sandboxing.md#SANDBOX-33) already requires. A
placeholder in a header, query parameter or path of a request to an allowed host that is not bound
is refused by OpenShell with HTTP 403 `credential_endpoint_mismatch`. Anywhere else it is a string
that resolves to nothing.

### 7.7 Lifecycle

bravebot never creates, updates or deletes a provider. Deleting the sandbox detaches it from that
sandbox alone, so several sessions may attach one provider. A person who rotates the token with
`openshell provider update` restarts the server from `/mcp`, since a running process keeps the
placeholder it started with. A provider deleted or detached while the server runs stops resolving,
and the server's calls at its token hosts fail until it is restarted with a provider that exists.

Providers inherit the backend's other limits: a session with no state directory, as an incognito
one, refuses the start ([SANDBOX-33](../specs/sandboxing.md#SANDBOX-33)), and a platform without
OpenShell support says the server is unsupported.

### 7.8 The image

The image must run under OpenShell's sandbox identity: OpenShell refuses an image that declares UID
or GID 0 as its user, or whose working directory that identity cannot use. The program's real path
is read with `sh` and `readlink` wherever hosts are allowed, which a declaration with a provider
always has, so the image needs a shell. Both are requirements of the OpenShell backend, not of
providers, and the start is refused where either is not met.

## 8. Guarantees

- **The value never reaches bravebot.** Against providers bravebot runs only `provider list`,
  `profile describe` and `sandbox provider status`, and OpenShell returns no value from any (R1).
- **The server starts with its placeholder.** The program starts only once every provider reports
  `ready` (R11).
- **The value never reaches the server.** The environment holds a placeholder, and OpenShell
  substitutes it only in an outbound request (R8).
- **The token works only at its token hosts.** Each binding is in bravebot's policy, and OpenShell
  refuses a placeholder elsewhere (R6, R9).
- **No provider widens the network.** Only endpointless profiles are attached, checked before the
  sandbox exists (R4).
- **What runs is what was approved.** Providers and token hosts are in the digest (R2).

**Blast radius.** Server code that misbehaves can use the token with every method the token's own
scope allows, at its token hosts, for as long as the session holds the server. It cannot read the
value, send it to another host, or reach a host the person did not approve. A fine-grained token
with narrow scopes bounds the damage at the token host. Data the server reads can still leave
through any allowed host, as it can today.

## 9. Changes to existing specifications

| Clause | Today | With this design |
|---|---|---|
| [SERVERS-23](../specs/mcp-servers.md#SERVERS-23) | `backend` and `image`, in the digest; a variable, stored value, `--dir`, `--http` or an argument naming a file on this machine beside `--openshell` is refused; the question, `get` and `list` say the server runs in OpenShell, from what image, for manifest runs only | Adds `providers` and `--provider`, with the rules of section 7.1, in the digest; the question, `get` and `list` also name each provider and its token hosts |
| [SERVERS-24](../specs/mcp-servers.md#SERVERS-24) | Starts the server in its sandbox; refuses variables, stored values, files, directories and images with no digest; `doctor` reports the version and gateway, and fails where the program is not found, is older than 0.1.7, or the gateway is not connected | Adds the provider check, attachment, narrowing of token hosts and the readiness wait; `doctor` checks each provider |
| [SANDBOX-33](../specs/sandboxing.md#SANDBOX-33) | Create with no network rule; one enforced port-443 rule per allowed host | Create attaches the declared providers; a token host's rule is inspected and names its provider |
| [credential-protection.md](../specs/credential-protection.md#where-the-design-lives) | Answer 3 is delivered by brokering | Also by OpenShell providers for sandboxed MCP servers |
| [credential-protection.md](../specs/credential-protection.md#where-the-design-lives), "Only one route runs upward" | Only discovery's enrol disposition moves a credential from a weaker answer to a stronger one | Adds a second route: a sandboxed MCP server's token moves from answer 5 to answer 3 when an OpenShell provider holds it |
| [openshell-mcp.md](openshell-mcp.md) | A declaration for OpenShell cannot name variables or stored values; credential providers are a possible extension | Points to this design for credentials |

The new rules are three clauses of their own:
[SERVERS-31](../specs/mcp-servers.md#SERVERS-31) for the declaration and what the person sees,
[SERVERS-32](../specs/mcp-servers.md#SERVERS-32) for the session's checks, narrowing, readiness
wait and `doctor`, and [SANDBOX-36](../specs/sandboxing.md#SANDBOX-36) for attaching providers and
the bound rule. SERVERS-23 and SERVERS-24 point to them.

## 10. Known costs

- **The approval binds a name.** Whoever can write providers on the gateway can change the value
  behind `my-github`, or recreate it with another type. The provider check catches a type change
  that adds endpoints. A change to another endpointless type whose variables differ is not caught,
  and the server fails at its token host. A changed value goes unnoticed, as it would in any secret
  store.
- **TLS to token hosts is inspected.** OpenShell decrypts it through a CA the sandbox trusts. A
  client that pins certificates or ignores the sandbox's trust settings fails at a token host.
- **Substitution is HTTP only.** A token in a request body, a cookie or a non-HTTP protocol is not
  substituted, so such a server fails closed at its token host.
- **`access: full` at token hosts.** bravebot does not narrow HTTP methods; the token's own scopes
  are the limit.
- **Setup outside bravebot.** The person imports an endpointless profile and creates the provider
  with OpenShell's CLI. The documentation carries an example profile.
- **Published images may not run.** An image that declares UID or GID 0 as its user, has a working
  directory the sandbox identity cannot use, or has no shell is refused by OpenShell or by the path
  lookup (section 7.8).
- **A check and the create are two steps.** A provider changed between them to an endpoint-bearing
  profile adds its rules at create; OpenShell then refuses the binding, the start is refused and the
  sandbox deleted before the program runs.

## 11. Risks and mitigations

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| A broad token is approved | Medium | High | The question names the token hosts; the documentation recommends a fine-grained token |
| A shared gateway's provider is changed by someone else | Low | High | The type check at each start; `doctor` shows each provider |
| OpenShell changes provider or binding behaviour | Medium | Medium | `doctor`'s minimum-version check; live tests cover R8, R9 and R11 on each release before the tracked version moves |
| A person reads 403 `credential_endpoint_mismatch` as a bravebot fault | Medium | Low | `/status` lists which hosts are token hosts |

## 12. Alternatives considered

- **bravebot creates a provider from `-e`.** It keeps today's install line, but bravebot reads the
  value and passes it to OpenShell, so the token touches bravebot's state and process table.
- **Hand the token in as a variable.** This is the native model and gives the server the value.
- **Accept endpoint-bearing profiles and require their endpoints to be approved hosts.** That keeps
  two sources of network authority, and a profile's rules apply to its own binaries, not to the
  server's program.
- **Bind every allowed host.** Simpler to declare, but the token becomes usable at hosts the server
  only needs to reach.
- **`allow_uninspected_credentials`.** It switches off a safeguard OpenShell imposes on credentialed
  endpoints by default, and gains nothing a `protocol: rest` rule lacks.

## 13. Stages and open questions

**Stages.**

1. The declaration, `--provider`, the digest, and what the person sees
   ([SERVERS-23](../specs/mcp-servers.md#SERVERS-23)).
2. The provider check, attachment, narrowing and rule set
   ([SERVERS-24](../specs/mcp-servers.md#SERVERS-24),
   [SANDBOX-33](../specs/sandboxing.md#SANDBOX-33)).
3. `doctor`, an example endpointless profile in the documentation, and live tests for R8, R9 and
   R11 with a GitHub server run in `python:3.13-slim`.

4. *Later, optional:* a declaration naming an OpenShell workspace, for gateways several people
   share; and `access: read-only` as an option on a token host's rule, for tokens with write
   scopes.

**Open questions.** None.

## 14. Claim

A sandboxed MCP server that needs a token runs with an OpenShell placeholder in place of the token.
bravebot never reads the value. The token can be used only at the hosts the person approved for it,
because bravebot's policy is the only binding and every profile it attaches is endpointless. Any
check that fails, the readiness wait included, stops the server before its program runs.
