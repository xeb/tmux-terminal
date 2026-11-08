"""Read-only recovery against a fake tmux. Run after cargo build --release."""
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
with tempfile.TemporaryDirectory(prefix="tmux-model-recovery-") as directory:
    temp = Path(directory)
    fixture = (ROOT / "tests/fixtures/session_model/hermes_provider.txt").read_text()
    state = {"command": "python", "text": fixture, "x": 2, "y": 0}
    state_file = temp / "state.json"
    state_file.write_text(json.dumps(state))
    fake = temp / "tmux"
    fake.write_text('''#!/usr/bin/env python3
import json,sys
from pathlib import Path
root=Path(__file__).parent
s=json.loads((root/'state.json').read_text())
def screen():
    if 'models' not in s: return s['text']
    if s.get('effort'):
        title='Reasoning effort for '+s['chosen']
        hint='Applies with the model switch'
        visible=['low','high','Keep current effort']
        cursor=0
    else:
        models=[m for m in s['models'] if s.get('filter','') in m]
        title='OpenRouter'
        hint=(f"Filter: {s['filter']}▏  ({len(models)}/{len(s['models'])} match — type to narrow, Backspace to clear)"
              if s.get('filter') else f"Select a model ({len(models)} available) — type to filter")
        selected=s.get('selected',0)
        offset=s.get('offset',0)
        if selected<offset: offset=selected
        elif selected>=offset+12: offset=selected-11
        s['offset']=offset
        (root/'state.json').write_text(json.dumps(s))
        visible=(models+['← Back','Cancel'])[offset:offset+12]
        cursor=selected-offset
    rows=['╭─ ⚙ Model Picker — '+title+' ─╮','│ '+hint+' │']
    rows += ['│ '+('❯ ' if i==cursor else '  ')+m+' │' for i,m in enumerate(visible)]
    return '\\n'.join(rows+['╰──╯','───','❯ Ask anything','───'])
if sys.argv[1]=='display-message':
    fmt=sys.argv[-1]
    if fmt=='#{pane_id}': print('%1')
    elif fmt=='#{pane_current_command}\\t#{pane_dead}': print(f"{s['command']}\\t0")
    elif fmt=='#{pane_current_path}': print(s.get('cwd',''))
    else: print(f"%1\\t{s['command']}\\t{s['x']}\\t{s['y']}\\t0\\t\\t")
elif sys.argv[1]=='capture-pane': print(screen())
elif sys.argv[1]=='send-keys' and s.get('runtime_switch'):
    args=sys.argv[4:]
    s.setdefault('keys',[]).append(args)
    if '-l' in args:
        s['literal']=args[-1]
    elif args[-1]=='Enter':
        lit=s.pop('literal','')
        if lit=='/exit':
            s['command']='bash';s['text']='$ \\n';s['x']=2;s['y']=0
        elif lit=='agy --dangerously-skip-permissions':
            s['command']='agy'
            s['text']='>\\n? for shortcuts                      Gemini 3.8 Flash · high\\n'
            s['x']=1;s['y']=0
    (root/'state.json').write_text(json.dumps(s))
elif sys.argv[1]=='send-keys' and 'models' in s:
    args=sys.argv[4:]
    s.setdefault('keys',[]).append(args)
    if '-l' in args:
        s['filter']=args[-1];s['selected']=0;s['offset']=0
    else:
        count=int(args[args.index('-N')+1]) if '-N' in args else 1
        key=args[-1]
        if key=='Up': s['selected']=max(0,s.get('selected',0)-count)
        elif key=='Down': s['selected']=min(len(s['models'])+1,s.get('selected',0)+count)
        elif key=='Escape': s['filter']='';s['selected']=0;s['offset']=0
        elif key=='Enter':
            s['chosen']=[m for m in s['models'] if s.get('filter','') in m][s.get('selected',0)]
            s['effort']=True
    (root/'state.json').write_text(json.dumps(s))
else:
    (root/'unexpected-command').write_text(repr(sys.argv))
    sys.exit(1)
''')
    fake.chmod(0o755)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env = dict(os.environ, PATH=f"{temp}:{os.environ['PATH']}", PORT=str(port),
               TMUX_HOSTS='[{"id":"model-test","ssh":null}]')
    process = subprocess.Popen([str(ROOT / "target/release/tmux-terminal")], cwd=ROOT,
                               env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{port}/api/config", timeout=1)
                break
            except OSError:
                time.sleep(.05)

        def call(action="inspect", **extra):
            request = urllib.request.Request(f"http://127.0.0.1:{port}/api/session-model",
                data=json.dumps({"target": "%1", "action": action, **extra}).encode(),
                headers={"Content-Type": "application/json"})
            try:
                response = urllib.request.urlopen(request, timeout=3)
            except urllib.error.HTTPError as error:
                response = error
            return response.status, json.load(response)

        status, data = call()
        assert status == 200 and data["menu"]["stage"] == "provider", data
        state.update(text=" ☤ example/model │ ctx -- │ 0s\n❯ Ask anything\n", y=1)
        state_file.write_text(json.dumps(state))
        status, data = call()
        assert status == 200 and data["closed"] and data["recovered"] and "applied" not in data, data
        state.update(text=fixture, command="bash")
        state_file.write_text(json.dumps(state))
        status, data = call()
        assert status == 409 and not data["success"], data
        assert not (temp / "unexpected-command").exists(), "inspect must never send keys"
        print("PASS: recovery reads live menus, recognizes a closed picker, rejects stale shell output, and sends no keys")
        models = [f"provider/model-{i:02}" for i in range(56)] + ["z-ai/glm-5.3-flash"]
        state.update(command="python", models=models, selected=28, offset=17, keys=[])
        state_file.write_text(json.dumps(state))
        _, data = call()
        status, data = call("catalog", fingerprint=data["menu"]["fingerprint"])
        assert status == 200 and data["catalog_complete"], data
        assert [o["id"] for o in data["menu"]["options"]] == ["openrouter/auto", "openrouter/free"] + models
        after = json.loads(state_file.read_text())
        assert after["selected"] == 0 and not any(k[-1] == "Enter" for k in after["keys"])
        # Returning from an effort menu can leave Hermes' previous native
        # filter active. Catalog reload must still recover every model.
        after.update(filter="glm", selected=0, offset=0)
        state_file.write_text(json.dumps(after))
        _, filtered = call()
        assert len(filtered["menu"]["options"]) == 1
        status, data = call("catalog", fingerprint=filtered["menu"]["fingerprint"])
        assert status == 200 and len(data["menu"]["options"]) == 59, data
        before_keys = json.loads(state_file.read_text())["keys"]
        status, auto_effort = call("select", fingerprint=data["menu"]["fingerprint"], model="openrouter/auto")
        assert status == 200 and auto_effort["menu"]["stage"] == "effort", auto_effort
        assert auto_effort["menu"]["title"].endswith("openrouter/auto"), auto_effort
        status, auto_high = call("select", fingerprint=auto_effort["menu"]["fingerprint"], model="openrouter/auto", index=3)
        assert status == 200 and auto_high["menu"]["cursor"] == 3 and auto_high["menu"]["options"][3]["id"] == "high", auto_high
        status, back_menu = call("back", fingerprint=auto_high["menu"]["fingerprint"])
        assert status == 200 and back_menu["menu"]["stage"] == "model", back_menu
        status, invalid = call("select", fingerprint=data["menu"]["fingerprint"], model="z-ai/glm\n")
        assert status == 409 and json.loads(state_file.read_text())["keys"] == before_keys
        status, chosen = call("select", fingerprint=data["menu"]["fingerprint"], model=models[-1])
        assert status == 200 and chosen["menu"]["stage"] == "effort", chosen
        after = json.loads(state_file.read_text())
        assert after["chosen"] == models[-1] and sum(k[-1] == "Enter" for k in after["keys"]) == 1
        print("PASS: reads all 57 paged models, pins openrouter/auto and openrouter/free, resets the viewport, and selects GLM by exact ID with one Enter")

        project_dir = temp / "sample-proj"
        project_dir.mkdir()
        (project_dir / "CLAUDE.md").write_text("# Instructions\n")
        state = {
            "runtime_switch": True,
            "command": "claude",
            "cwd": str(project_dir),
            "text": "Claude Code v2.1.311\n❯\n  ⏵⏵ bypass permissions on\n",
            "x": 2,
            "y": 1,
            "keys": [],
        }
        state_file.write_text(json.dumps(state))
        status, same = call("change_runtime", agent="claude")
        assert status == 409 and "already running Claude" in same["error"], same
        status, bad = call("change_runtime", agent="codex")
        assert status == 409 and "disabled" in bad["error"].lower(), bad
        status, switched = call("change_runtime", agent="agy")
        assert status == 200 and switched["switched"] and switched["agent"] == "agy", switched
        assert (project_dir / "AGENTS.md").is_symlink() and (project_dir / "GEMINI.md").is_symlink()
        print("PASS: change_runtime exits Claude cleanly, creates instruction symlinks, and launches AGY")
    finally:
        process.terminate()
        process.wait(timeout=5)

