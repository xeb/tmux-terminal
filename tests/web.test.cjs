const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const flush = () => new Promise(resolve => setImmediate(resolve));

test('Hermes token-count footer clears stale working status after a turn', () => {
    const source = fs.readFileSync('static/app.js', 'utf8');
    const context = vm.createContext({});
    vm.runInContext(source.slice(source.indexOf('const HERMES_SPINNER'), source.indexOf('function isEuniceFooter')) +
        source.slice(source.indexOf('function isPiComposerRule'), source.indexOf('function parseCodexWorking')), context);
    const idle = fs.readFileSync('tests/fixtures/hermes/idle_after_turn.txt', 'utf8').trimEnd().split('\n');
    const busy = ['( •_•)>⌐■-■ mulling... ⏱ 4s', '☤ ❯ msg=interrupt · /queue · /bg · /steer · Ctrl+C cancel'];
    assert.equal(context.parseHermesWorking(idle), null);
    assert.equal(context.parseHermesWorking([...busy, ...idle]), null);
    assert.equal(context.parseHermesWorking([...idle, ...busy]).verb, 'Mulling');
    assert.equal(context.isHermesStatus(busy[1]), false);
    assert.equal(context.isHermesStatus('╭─ ☤ Hermes ───╮'), false);
});

test('Pi working border and elapsed timer clear once the idle composer returns', () => {
    const source = fs.readFileSync('static/app.js', 'utf8');
    const context = vm.createContext({});
    vm.runInContext(source.slice(source.indexOf('const HERMES_SPINNER'), source.indexOf('function isEuniceFooter')) +
        source.slice(source.indexOf('function isPiComposerRule'), source.indexOf('function parseCodexWorking')), context);
    const working = [
        '$ cargo test',
        'Elapsed 2.4s',
        '── ⠸ Working ───────────────────────────────────────────────',
        '────────────────────────────────────────────────────────────',
        '~/p/tmux (main)',
        '1.2%/262k (auto)  (abliteration) abliterated-model-large-v2 • medium',
    ];
    assert.deepEqual({ ...context.parsePiWorking(working) }, { verb: 'Working', meta: '2.4s' });

    const compacting = [
        '── ⠋ Compacting context... (escape to cancel) ──────────────',
        '────────────────────────────────────────────────────────────',
        '~/p/tmux (main)',
        '82.0%/262k (auto)  (openrouter) z-ai/glm-5-turbo • high',
    ];
    assert.deepEqual({ ...context.parsePiWorking(compacting) }, { verb: 'Compacting context', meta: '' });

    const idleAfter = [
        ...working,
        '────────────────────────────────────────────────────────────',
        '────────────────────────────────────────────────────────────',
        '~/p/tmux (main)',
        '1.4%/262k (auto)  (abliteration) abliterated-model-large-v2 • medium',
    ];
    assert.equal(context.parsePiWorking(idleAfter), null);
});

test('Grok minimal spinner and timer clear once the idle composer returns', () => {
    const source = fs.readFileSync('static/app.js', 'utf8');
    const context = vm.createContext({});
    vm.runInContext(source.slice(source.indexOf('const HERMES_SPINNER'), source.indexOf('function isEuniceFooter')) +
        source.slice(source.indexOf('function isPiComposerRule'), source.indexOf('function parseCodexWorking')), context);
    const working = [
        '⠙ Waiting for response… 1.2s                                                             1.2s ⇣1.33k',
        '❯',
        'grok-4.6 · always-approve · 1.3K / 500K (0%) · ctrl+o transcript',
    ];
    assert.deepEqual({ ...context.parseGrokWorking(working) }, { verb: 'Waiting for response', meta: '1.2s' });

    const idleAfter = [
        ...working,
        'minimal · /help',
        '❯',
        'grok-4.6 · always-approve · 1.4K / 500K (0%) · ctrl+o transcript',
    ];
    assert.equal(context.parseGrokWorking(idleAfter), null);
});

test('white and cream ANSI foregrounds render black without changing terminal state', () => {
    const context = vm.createContext({});
    vm.runInContext(fs.readFileSync('static/terminal.js', 'utf8') +
        '\nglobalThis.render = renderTerminalOutput; globalThis.state = freshAnsiState();', context);
    for (const sgr of ['37', '97', '38;5;7', '38;5;15', '38;5;231', '38;5;230', '38;5;250', '38;2;255;255;255', '38;2;248;248;240']) {
        assert.match(context.render(`\x1b[${sgr}mtext`), /color:#000[;"]/);
    }
    // The house status bar and reverse-video selections must not become
    // black-on-black when their white foreground is remapped.
    assert.match(context.render('\x1b[38;5;250;48;5;234mstatus'), /color:#000;background-color:rgb\(227,227,227\)/);
    assert.match(context.render('\x1b[40mdefault'), /color:#000;background-color:rgb\(238,238,238\)/);
    assert.match(context.render('\x1b[7mreverse'), /color:#000;background-color:var\(--terminal-bg\)/);
    assert.match(context.render('\x1b[30;107;7mreverse'), /color:#000;background-color:rgb\(238,238,238\)/);
    assert.match(context.render('\x1b[30;107mlight background'), /color:rgb\(17,17,17\);background-color:rgb\(255,255,255\)/);
    assert.match(context.render('\x1b[38;5;240mgray'), /color:rgb\(88,88,88\)/);
    assert.match(context.render('\x1b[97mfirst', context.state), /color:#000/);
    assert.equal(context.state.fg, 'rgb(255,255,255)');
    assert.match(context.render('next line', context.state), /color:#000/);
    assert.equal(context.render('\x1b[0mreset', context.state), 'reset');
});

test('AGY thought and tool traces are classified distinctly from reply start rows', () => {
    const children = [];
    const element = {
        scrollHeight: 100, scrollTop: 100, clientHeight: 100,
        get childNodes() { return children; },
        get firstChild() { return children[0] || null; },
        replaceChildren() { children.length = 0; },
        insertBefore(node, cursor) {
            const existing = children.indexOf(node);
            if (existing >= 0) children.splice(existing, 1);
            const idx = cursor ? children.indexOf(cursor) : -1;
            if (idx >= 0) children.splice(idx, 0, node);
            else children.push(node);
        },
    };
    const document = {
        createElement(tag) {
            const node = {
                tag, className: '', innerHTML: '', isConnected: true,
                get nextSibling() {
                    const i = children.indexOf(node);
                    return i >= 0 ? (children[i + 1] || null) : null;
                },
                remove() {
                    const i = children.indexOf(node);
                    if (i >= 0) children.splice(i, 1);
                    node.isConnected = false;
                },
            };
            return node;
        },
    };
    const context = vm.createContext({ document });
    vm.runInContext(fs.readFileSync('static/terminal.js', 'utf8') + '\nglobalThis.Renderer = TerminalRenderer;', context);
    const renderer = new context.Renderer(element);
    const transcript = [
        '\x1b[90m────────────────────────────────────────────────────────────',
        '\x1b[1m\x1b[34m> my kids want to bury Eddie. So i sealed him in a plastic bag\x1b[0m',
        '\x1b[1m\x1b[34m  and put him in the freezer\x1b[0m',
        '',
        '\x1b[37m▸ Thought for 13s, 719 tokens\x1b[39m',
        '\x1b[37m  Sealing Eddie in a plastic bag and placing him in the freezer appears to be a reasonable temporary measure...\x1b[39m',
        '  That was the right call—sealing him and putting him in the freezer gives you all the time you need.',
        '',
        '  When you are ready to bury him, a few small tips:',
        '\x1b[32m●\x1b[39m \x1b[1m\x1b[33mRan\x1b[0m \x1b[37m(git status -s)\x1b[39m \x1b[37m(ctrl+o to expand)\x1b[39m',
        '',
        '  Follow-up reply after tool execution.',
        '\x1b[90m────────────────────────────────────────────────────────────',
        '? for shortcuts                                 \x1b[2mGemini 4 Argon · high',
    ].join('\n');
    renderer.render(transcript, true);
    assert.deepEqual(children.map(node => node.className), [
        'terminal-line',
        'terminal-line agy-prompt',
        'terminal-line agy-prompt',
        'terminal-line agy-trace-blank',
        'terminal-line agy-trace',
        'terminal-line agy-trace agy-thought-body',
        'terminal-line agy-reply agy-reply-start',
        'terminal-line',
        'terminal-line agy-reply',
        'terminal-line agy-trace',
        'terminal-line agy-trace-blank',
        'terminal-line agy-reply agy-reply-start',
        'terminal-line',
        'terminal-line',
    ]);
});

function harness() {
    let now = 0, id = 0;
    const timers = new Map();
    const context = vm.createContext({
        AbortController,
        setTimeout(fn, delay) { timers.set(++id, { fn, at: now + delay }); return id; },
        clearTimeout(id) { timers.delete(id); },
    });
    vm.runInContext(fs.readFileSync('static/terminal.js', 'utf8') + '\nglobalThis.Poller = AdaptivePoller;', context);
    return {
        Poller: context.Poller,
        async advance(ms) {
            const end = now + ms;
            while (true) {
                const due = [...timers].filter(([, timer]) => timer.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
                if (!due) break;
                now = due[1].at;
                timers.delete(due[0]);
                due[1].fn();
                await flush();
            }
            now = end;
            await flush();
        },
    };
}

test('slow captures never overlap; bursts coalesce and await a fresh result', async () => {
    const { Poller, advance } = harness();
    const requests = [];
    const poller = new Poller(() => new Promise(resolve => requests.push(resolve)));
    poller.start();
    await flush();
    let completed = 0;
    poller.request().then(() => completed++);
    poller.request().then(() => completed++);
    await advance(2000);
    assert.equal(requests.length, 1);
    requests[0](true);
    await flush();
    assert.equal(completed, 0);
    await advance(0);
    assert.equal(requests.length, 2);
    requests[1](false);
    await flush();
    assert.equal(completed, 2);
    await advance(4999);
    assert.equal(requests.length, 2);
    await advance(1);
    assert.equal(requests.length, 3);
    poller.stop();
    requests[2](false);
});

test('responses from a stopped generation cannot repaint a newly selected target', async () => {
    const { Poller, advance } = harness();
    const pending = [];
    const painted = [];
    let target = 'A';
    const poller = new Poller(async (signal, current) => {
        const capturedTarget = target;
        await new Promise(resolve => pending.push({ resolve, signal }));
        if (current()) painted.push(capturedTarget);
        return false;
    });
    poller.start();
    await flush();
    target = 'B';
    poller.start();
    assert.equal(pending[0].signal.aborted, true);
    pending[0].resolve();
    await flush();
    await advance(0);
    pending[1].resolve();
    await flush();
    assert.deepEqual(painted, ['B']);
    poller.stop();
});

test('failed startup retries, backs off, and pauses until resumed', async () => {
    const { Poller, advance } = harness();
    let attempts = 0;
    const poller = new Poller(async () => {
        attempts++;
        if (attempts < 3) throw new Error('offline');
        return true;
    }, { active: 1000, idle: 3000, maximum: 6000 });
    poller.start();
    await flush();
    await advance(2999);
    assert.equal(attempts, 1);
    await advance(1);
    assert.equal(attempts, 2);
    poller.stop();
    await advance(60000);
    assert.equal(attempts, 2);
    poller.start();
    await flush();
    assert.equal(attempts, 3);
    await advance(1000);
    assert.equal(attempts, 4);
    poller.stop();
});

test('a hung request times out and does not accumulate more requests', async () => {
    const { Poller, advance } = harness();
    let attempts = 0;
    const poller = new Poller(signal => new Promise((resolve, reject) => {
        attempts++;
        signal.addEventListener('abort', () => reject(new Error('aborted')), { once: true });
    }));
    poller.start();
    await flush();
    await advance(9999);
    assert.equal(attempts, 1);
    await advance(1);
    await advance(3000);
    assert.equal(attempts, 2);
    poller.stop();
});

test('multiline wrapped URLs reassemble into a single working href across all lines', () => {
    const children = [];
    const element = {
        scrollHeight: 100, scrollTop: 100, clientHeight: 100,
        get childNodes() { return children; },
        get firstChild() { return children[0] || null; },
        replaceChildren() { children.length = 0; },
        insertBefore(node, cursor) {
            const existing = children.indexOf(node);
            if (existing >= 0) children.splice(existing, 1);
            const idx = cursor ? children.indexOf(cursor) : -1;
            if (idx >= 0) children.splice(idx, 0, node);
            else children.push(node);
        },
    };
    const document = {
        createElement(tag) {
            const node = {
                tag, className: '', innerHTML: '', isConnected: true,
                get nextSibling() {
                    const i = children.indexOf(node);
                    return i >= 0 ? (children[i + 1] || null) : null;
                },
                remove() {
                    const i = children.indexOf(node);
                    if (i >= 0) children.splice(i, 1);
                    node.isConnected = false;
                },
            };
            return node;
        },
    };
    const context = vm.createContext({ document });
    vm.runInContext(fs.readFileSync('static/terminal.js', 'utf8') + '\nglobalThis.Renderer = TerminalRenderer;', context);
    const renderer = new context.Renderer(element);

    // Real capture from gbc window: 4-line underlined Google Doc URL with 2-space indent
    const gbcDocUrl = 'https://docs.google.com/document/d/1Cl2KdABkX0r7OiY6pRRA6gK1L4CkHJXvotErzFw9mxs/edit?tab=t.fq9nrq6okg8z';
    const testflightUrl = 'https://appstoreconnect.apple.com/apps/6805962705/testflight/ios';
    const localUrl = 'http://127.0.0.1:7546/workflows/advent-2026-daily-family-meditation/review';
    const promptUrl = 'https://mark.flowdle.com/workflows/advent-2026-daily-family-meditation/live';

    const transcript = [
        '  • \x1b[1mDirect link to the new tab:\x1b[0m \x1b[1mAxxess next — Status Codes\x1b[0m \x1b[4mhttps://docs.\x1b[0m',
        '  \x1b[4mgoogle.\x1b[0m',
        '  \x1b[4mcom/document/d/1Cl2KdABkX0r7OiY6pRRA6gK1L4CkHJXvotErzFw9mxs/edit?tab=t.\x1b[0m',
        '  \x1b[4mfq9nrq6okg8z\x1b[0m',
        '  \x1b[1mTables Added (13 total)\x1b[0m',
        '  • \x1b[1mTestFlight:\x1b[0m \x1b[4mhttps://appstoreconnect.apple.\x1b[0m',
        '  \x1b[4mcom/apps/6805962705/testflight/ios\x1b[0m',
        '  • \x1b[1mVerified live\x1b[0m on \x1b[94mhttp://127.0.0.1:7546/workflows/advent-2026-daily-\x1b[39m',
        '  \x1b[94mfamily-meditation/review\x1b[39m (no schedule chip)',
        '\x1b[1m\x1b[34m> https://mark.flowdle.com/workflows/advent-2026-daily-family-meditation/live\x1b[0m',
        '\x1b[1m\x1b[34m  should NOT redirect to\x1b[0m',
        'https://example.com/very/long/path/that/hard/wraps/at/eighty/columns/in/a/plain/',
        'shell/output?foo=1&bar=2.',
    ].join('\n');

    renderer.render(transcript, true);

    const hrefs = (idx) => [...children[idx].innerHTML.matchAll(/href="([^"]+)"/g)].map(m => m[1]);

    // All 4 lines of the Google Doc link carry the complete href
    assert.deepEqual(hrefs(0), [gbcDocUrl]);
    assert.deepEqual(hrefs(1), [gbcDocUrl]);
    assert.deepEqual(hrefs(2), [gbcDocUrl]);
    assert.deepEqual(hrefs(3), [gbcDocUrl]);
    assert.deepEqual(hrefs(4), []);

    // 2-line TestFlight underlined link
    assert.deepEqual(hrefs(5), [testflightUrl]);
    assert.deepEqual(hrefs(6), [testflightUrl]);

    // 2-line colored code-span link followed by prose on line 2
    assert.deepEqual(hrefs(7), [localUrl]);
    assert.deepEqual(hrefs(8), [localUrl]);
    assert.match(children[8].innerHTML, /<\/a><\/span> \(no schedule chip\)$/);

    // Negative case: prompt URL followed by English prose must NOT join
    assert.deepEqual(hrefs(9), [promptUrl]);
    assert.deepEqual(hrefs(10), []);

    // Plain col-0 hard-wrapped URL with & query param and trailing sentence period
    assert.deepEqual(hrefs(11), ['https://example.com/very/long/path/that/hard/wraps/at/eighty/columns/in/a/plain/shell/output?foo=1&amp;bar=2']);
    assert.deepEqual(hrefs(12), ['https://example.com/very/long/path/that/hard/wraps/at/eighty/columns/in/a/plain/shell/output?foo=1&amp;bar=2']);
    assert.match(children[12].innerHTML, /<\/a>\.$/);
});

test('dark mode preserves XTerm ANSI colors, boldColors promotion, 256/truecolor, and re-renders live on toggle', () => {
    const children = [];
    const element = {
        scrollHeight: 100, scrollTop: 100, clientHeight: 100,
        get childNodes() { return children; },
        get firstChild() { return children[0] || null; },
        replaceChildren() { children.length = 0; },
        insertBefore(node, cursor) {
            const existing = children.indexOf(node);
            if (existing >= 0) children.splice(existing, 1);
            const idx = cursor ? children.indexOf(cursor) : -1;
            if (idx >= 0) children.splice(idx, 0, node);
            else children.push(node);
        },
    };
    const document = {
        createElement(tag) {
            const node = {
                tag, className: '', innerHTML: '', isConnected: true,
                get nextSibling() {
                    const i = children.indexOf(node);
                    return i >= 0 ? (children[i + 1] || null) : null;
                },
                remove() {
                    const i = children.indexOf(node);
                    if (i >= 0) children.splice(i, 1);
                    node.isConnected = false;
                },
            };
            return node;
        },
    };
    const context = vm.createContext({ document });
    vm.runInContext(
        fs.readFileSync('static/terminal.js', 'utf8') +
        '\nglobalThis.render = renderTerminalOutput; globalThis.state = freshAnsiState; globalThis.Renderer = TerminalRenderer;',
        context,
    );

    // XTerm default 16-color palette & boldColors promotion (bold SGR 34 -> color12 #5c5cff, bold SGR 33 -> #ffff00)
    assert.match(context.render('\x1b[32m●\x1b[0m', context.state(), null, 'dark'), /color:rgb\(0,205,0\)/);
    assert.match(context.render('\x1b[1;33mExplored\x1b[0m', context.state(), null, 'dark'), /color:rgb\(255,255,0\);font-weight:700/);
    assert.match(context.render('\x1b[1;34m> prompt\x1b[0m', context.state(), null, 'dark'), /color:rgb\(92,92,255\);font-weight:700/);
    assert.match(context.render('\x1b[37mThought\x1b[0m', context.state(), null, 'dark'), /color:rgb\(229,229,229\)/);
    assert.match(context.render('\x1b[90mrule\x1b[0m', context.state(), null, 'dark'), /color:rgb\(127,127,127\)/);
    // 256-color RGB cube and 24-bit truecolor stay full color in dark mode
    assert.match(context.render('\x1b[38;5;69mblue\x1b[0m', context.state(), null, 'dark'), /color:rgb\(95,135,255\)/);
    assert.match(context.render('\x1b[38;2;222;166;99morange\x1b[0m', context.state(), null, 'dark'), /color:rgb\(222,166,99\)/);
    // Bright background with default foreground gets dark ink for contrast
    assert.match(context.render('\x1b[42mstatus\x1b[0m', context.state(), null, 'dark'), /color:#111318;background-color:rgb\(0,205,0\)/);
    // Reverse video swaps dark terminal bg/fg cleanly
    assert.match(context.render('\x1b[7mrev\x1b[0m', context.state(), null, 'dark'), /color:var\(--terminal-bg\);background-color:var\(--matrix-green\)/);

    // Live theme switch on TerminalRenderer immediately re-renders cached text
    const renderer = new context.Renderer(element);
    renderer.render('\x1b[32m●\x1b[39m \x1b[1m\x1b[33mExplored\x1b[0m', true);
    assert.match(children[0].innerHTML, /color:rgb\(107,107,107\)/); // monochrome green in light mode
    renderer.setTheme('dark');
    assert.match(children[0].innerHTML, /color:rgb\(0,205,0\)/); // full XTerm green in dark mode
    assert.match(children[0].innerHTML, /color:rgb\(255,255,0\)/); // bold XTerm yellow in dark mode
    renderer.setTheme('light');
    assert.match(children[0].innerHTML, /color:rgb\(107,107,107\)/);
});
