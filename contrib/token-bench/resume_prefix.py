"""Build the debug CLI, then run PYTHONPATH=contrib/token-bench python3 contrib/token-bench/resume_prefix.py.

Compare the six requests of multi_turn on loopback. Sizes are compact JSON bytes,
not token counts. No tokenizer, cache, or provider-side gateway runs here.
"""
import http.server
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading

import bench


CLI = Path(__file__).resolve().parents[2] / 'target/debug/bravebot'
ARGS = {'path': 'notes.txt', 'why': 'Read the synthetic notes.'}


def events(path, model, answer):
    if path == '/v1/responses':
        if answer:
            item = dict(type='message', role='assistant', content=[dict(type='output_text', text=answer)])
            yield dict(type='response.output_text.delta', output_index=0, content_index=0, delta=answer)
        else:
            item = dict(type='function_call', call_id='call_1', name='read_file', arguments=json.dumps(ARGS))
        yield dict(type='response.output_item.done', output_index=0, item=item)
        yield dict(type='response.completed', response=dict(model=model, status='completed', output=[item]))
    else:
        yield dict(type='message_start', message=dict(id='msg_1', role='assistant', model=model,
                                                       content=[], usage=dict(input_tokens=1, output_tokens=0)))
        block = dict(type='text', text='') if answer else dict(type='tool_use', id='call_1', name='read_file', input={})
        yield dict(type='content_block_start', index=0, content_block=block)
        delta = dict(type='text_delta', text=answer) if answer else dict(type='input_json_delta', partial_json=json.dumps(ARGS))
        yield dict(type='content_block_delta', index=0, delta=delta)
        yield dict(type='content_block_stop', index=0)
        yield dict(type='message_delta', delta=dict(stop_reason='end_turn' if answer else 'tool_use'),
                   usage=dict(output_tokens=1))
        yield dict(type='message_stop')


class Endpoint(bench.RetryEndpoint):
    def do_POST(self):
        if self.path != self.server.route:
            return self._send(404, b'{}')
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        index = len(self.server.bodies)
        self.server.bodies.append(body)
        if index >= 6:
            return self._send(400, b'{}')
        answer = [None, 'ok', *(bench._note_value(n) for n in (17, 88, 3, 111))][index]
        if self.path == '/v1/chat/completions':
            message = dict(role='assistant', content=answer)
            if not answer:
                message['tool_calls'] = [dict(type='function', id='call_1', function=dict(
                    name='read_file', arguments=json.dumps(ARGS)))]
            frames = bench.fake_frames(body, message, dict(prompt_tokens=1, completion_tokens=1))
        else:
            frames = (f"event: {event['type']}\ndata: {json.dumps(event)}\n\n"
                      for event in events(self.path, body['model'], answer))
        self._send(200, ''.join(frames).encode(), 'text/event-stream')


def capture(server, root, model, sdk, keyed):
    scenario = next(s for s in bench.scenarios() if s.name == 'multi_turn')
    work = root / 'work'
    work.mkdir()
    scenario.setup(work)
    host = f'http://127.0.0.1:{server.server_port}'
    # BACKEND-61: overriding openai's host alone would select chat completions.
    provider = dict(env=[], npm=sdk, options=dict(baseURL=host + '/v1', setCacheKey=keyed), models={model: {}})
    (root / 'settings.json').write_text(json.dumps({'provider': {'bench': provider}}))
    env = dict(HOME=str(root), BRAVEBOT_HOME=str(root), BRAVE_AI_CHAT_ENDPOINT=host,
               SERVICES_KEY_AICHAT='bench', BRAVE_SERVICES_KEY_ID='bench', PATH=os.defpath)
    session = None
    for i, turn in enumerate(scenario.turns):
        cmd = [CLI, '--safe', '--trust-workspace', '--model', 'bench/' + model, '--json-stream', '-p', turn.prompt]
        if session:
            cmd += ['--resume', session]
        run = subprocess.run(cmd, env=env, cwd=work, stdin=subprocess.DEVNULL, capture_output=True,
                             text=True, timeout=30)
        if run.returncode:
            raise RuntimeError(f'{server.route} turn {i+1}: CLI exited {run.returncode}')
        result, current = bench.parse_bravebot(run.stdout)
        assert current and (not session or current == session)
        session = current
        assert turn.check(work, result.reply) and result.reads == ([] if i else ['notes.txt'])
        assert len(server.bodies) == i + 2
    assert len(server.bodies) == 6


def first(a, b, path=''):
    if isinstance(a, dict) and isinstance(b, dict):
        for key in dict.fromkeys([*a, *b]):
            field = f'{path}.{key}'
            if key not in a or key not in b:
                return field
            changed = first(a[key], b[key], field)
            if changed:
                return changed
        if list(a) != list(b):
            return path + ' key order'
    elif isinstance(a, list) and isinstance(b, list):
        for i, (x, y) in enumerate(zip(a, b)):
            changed = first(x, y, f'{path}[{i}]')
            if changed:
                return changed
        if len(a) != len(b):
            return path + ' length'
    elif a != b or type(a) is not type(b):
        if isinstance(a, str) and isinstance(b, str):
            offset = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
            return f'{path} character {offset}'
        return path
    return None


def unmark(value, marks, path=''):
    if isinstance(value, list):
        return [unmark(x, marks, f'{path}[{i}]') for i, x in enumerate(value)]
    if not isinstance(value, dict):
        return value
    if 'cache_control' in value:
        marks[path] = value['cache_control']
    return {k: unmark(v, marks, f'{path}.{k}') for k, v in value.items() if k != 'cache_control'}


def size(value):
    return len(json.dumps(value, ensure_ascii=False, separators=(',', ':')).encode())


def check_marks(route, body, marks):
    if route.endswith('responses'):
        assert not marks
        return
    messages = body['messages']
    expected = {f".tools[{len(body['tools']) - 1}]"}
    if route.endswith('messages'):
        expected.add(f".system[{len(body['system']) - 1}]")
        expected.add(f".messages[{len(messages) - 1}].content[{len(messages[-1]['content']) - 1}]")
    else:
        expected.add('.messages[0].content[0]')
        last = max(i for i, m in enumerate(messages) if m['role'] == 'user')
        expected.add(f'.messages[{last}].content[0]')
        answers = [i for i, m in enumerate(messages[:last]) if m['role'] == 'assistant' and m.get('content')]
        if answers:
            expected.add(f'.messages[{answers[-1]}].content[0]')
    assert set(marks) == expected, (marks, expected)
    assert all(mark['type'] == 'ephemeral' for mark in marks.values())


def compare(server, model, keyed):
    key = 'input' if server.route.endswith('responses') else 'messages'
    previous = None
    failures = []
    for i, body in enumerate(server.bodies):
        assert body['model'] == model and body['tools'] and body[key]
        cache_key = body.get('prompt_cache_key')
        assert bool(cache_key) == keyed
        assert 'session_id' not in body  # BACKEND-69: loopback isn't OpenRouter's host.
        if i:
            assert bench._note_value(111) in json.dumps(body[key]), 'missing trusted tool result'
        marks = {}
        plain = unmark(body, marks)
        check_marks(server.route, body, marks)
        plain.pop('prompt_cache_key', None)
        print(model, server.route, i + 1, 'key enabled:', keyed,
              'marks', ','.join(marks) or '-')
        if previous:
            old, clean = previous
            items = body[key]
            # Chat emits consecutive user messages, so losing a message in the
            # replay can move the new answer before the previous array's end.
            n = max(j for j, x in enumerate(items) if x.get('role') == 'assistant' or x.get('type') == 'function_call')
            tail = items[n:]
            raw = first(old, {**body, key: items[:n]})
            replay = {**plain, key: plain[key][:n]}
            # Chat marks wrap one string in a text block. Report the wire change
            # separately, then compare the words without that representation.
            for part in (clean, replay) if server.route.endswith('completions') else ():
                for message in part[key]:
                    content = message.get('content')
                    if isinstance(content, list) and len(content) == 1 and set(content[0]) == {'type', 'text'} and content[0]['type'] == 'text':
                        message['content'] = content[0]['text']
            change = first(clean, replay)
            rotated = old.get('prompt_cache_key') != cache_key
            if change:
                failures.append(f'{server.route} {model} request {i+1}: {change}')
            print('  first wire:', raw, 'first content:', change,
                  'key rotated:', rotated,
                  'appended:', [(x.get('role', x.get('type')), size(x)) for x in tail])
        previous = body, plain
    return failures


def main():
    failures = []
    for route, model, sdk, keyed in [
        ('responses', 'gpt-5.6-luna', '@ai-sdk/openai', False),
        ('messages', 'claude-sonnet-5-5', '@ai-sdk/anthropic', False),
        ('chat/completions', 'anthropic/claude-sonnet-5.5', '@ai-sdk/openai-compatible', False),
        ('chat/completions', 'gpt-5.6-luna', '@ai-sdk/openai-compatible', True),
    ]:
        with http.server.ThreadingHTTPServer(('127.0.0.1', 0), Endpoint) as server, tempfile.TemporaryDirectory() as root:
            server.route = '/v1/' + route
            server.bodies = []
            threading.Thread(target=server.serve_forever, daemon=True).start()
            try:
                capture(server, Path(root), model, sdk, keyed)
                failures.extend(compare(server, model, keyed))
            finally:
                server.shutdown()
    if failures:
        raise SystemExit('\n'.join(failures))


if __name__ == '__main__':
    main()
