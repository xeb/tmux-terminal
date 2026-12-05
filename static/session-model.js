// Native CLI menus supply the choices and confirm every change. The pane id
// returned on open pins this dialog even if tmux window indexes are reordered.
(() => {
    const style = document.createElement('style');
    style.textContent = `
        #sessionModelModal { container-type: size; }
        .sm-dialog { width: min(580px, calc(100vw - 24px)); max-height: 100%; display: flex; flex-direction: column; background: var(--terminal-bg); border: 1px solid var(--matrix-green); box-shadow: 0 12px 60px #0008; }
        .sm-context, .sm-note { padding: 10px 16px; font-size: .7rem; color: var(--matrix-dim); overflow-wrap: anywhere; }
        .sm-context { border-bottom: 1px solid var(--matrix-dim); }
        .sm-body { overflow-y: auto; min-height: 0; padding: 12px 16px; }
        .sm-label { font-size: .65rem; letter-spacing: .1em; margin: 0 0 8px; }
        .sm-options { display: grid; gap: 6px; margin-bottom: 16px; }
        .sm-option { display: block; text-align: left; white-space: normal; overflow-wrap: anywhere; padding: 10px 12px; width: 100%; }
        .sm-dialog [hidden] { display: none; }
        .sm-option[aria-pressed="true"] { background: var(--matrix-green); color: var(--void); border-color: var(--matrix-green); }
        .sm-description { display: block; font-size: .65rem; font-weight: normal; opacity: .8; margin-top: 4px; }
        .sm-effort { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
        .sm-effort-value { min-width: 80px; text-align: center; font-size: .8rem; }
        .sm-error { color: var(--matrix-green); padding: 0 16px; font-size: .75rem; }
        .sm-actions { display: flex; justify-content: flex-end; gap: 8px; padding: 12px 16px; border-top: 1px solid var(--matrix-dim); }
        .sm-actions .menu-btn { min-height: 36px; }
        .sm-dialog button:disabled { opacity: .45; cursor: wait; }
        .sm-filter { width: 100%; margin: 0 0 12px; box-sizing: border-box; }
        .sm-search-tools { position: sticky; top: -12px; z-index: 1; background: var(--terminal-bg); padding: 12px 0 4px; }
        .sm-search-tools input, .sm-sort { font-size: 16px; }
        .sm-sort { width: 100%; background: var(--terminal-bg); color: var(--matrix-green); border: 1px solid var(--matrix-dim); padding: 8px; }
        .sm-results, .sm-ranking-source { font-size: .65rem; color: var(--matrix-dim); margin: 8px 0; overflow-wrap: anywhere; }
        .sm-ranking-source a { color: inherit; }
        .sm-actions, .sm-context, .sm-note, .sm-dialog .modal-header { flex-shrink: 0; }
        @container (max-height: 500px) {
            .sm-search-tools { position: static; padding-top: 0; }
            .sm-context { display: none; }
            .sm-note { padding: 4px 16px; }
            .sm-actions { padding: 6px 16px; }
            .sm-ranking-source { display: none; }
        }
        .sm-claude-menu {
            position: fixed;
            z-index: 1200;
            width: min(252px, calc(100vw - 12px));
            background: var(--terminal-bg);
            border: 1px solid var(--matrix-green);
            box-shadow: 0 8px 32px rgba(0, 0, 0, 0.22);
            display: none;
            flex-direction: column;
        }
        .sm-claude-menu.show { display: flex; }
        .sm-claude-menu [hidden] { display: none; }
        .sm-claude-item {
            display: flex;
            flex-direction: column;
            align-items: flex-start;
            gap: 2px;
            width: 100%;
            min-height: 44px;
            padding: 8px 12px;
            border: 0;
            border-bottom: 1px solid var(--matrix-dim);
            background: transparent;
            color: var(--matrix-green);
            font: 700 0.72rem 'IBM Plex Mono', monospace;
            letter-spacing: 0.06em;
            text-align: left;
            cursor: pointer;
        }
        #claudeMenuRuntime { border-bottom: 0; }
        .sm-claude-item:hover,
        .sm-claude-item:focus-visible,
        .sm-claude-item:active {
            background: var(--matrix-green);
            color: var(--void);
            outline: none;
        }
        .sm-claude-sub {
            font-size: 0.6rem;
            font-weight: 400;
            letter-spacing: 0.02em;
            color: var(--matrix-dim);
        }
        .sm-claude-item:hover .sm-claude-sub,
        .sm-claude-item:focus-visible .sm-claude-sub,
        .sm-claude-item:active .sm-claude-sub {
            color: var(--void);
            opacity: 0.82;
        }
        .sm-runtime-row {
            display: flex;
            align-items: center;
            justify-content: space-between;
            width: 100%;
            gap: 8px;
        }
        .sm-runtime-caret {
            font-size: 0.68rem;
            opacity: 0.85;
        }
        .sm-runtime-choices {
            display: grid;
            grid-template-columns: repeat(2, minmax(0, 1fr));
            gap: 6px;
            padding: 8px 10px 10px;
            border-top: 1px solid var(--matrix-dim);
            background: var(--terminal-bg);
        }
        .sm-runtime-btn {
            display: flex;
            flex-direction: column;
            align-items: flex-start;
            justify-content: center;
            min-height: 38px;
            padding: 6px 8px;
            border: 1px solid var(--matrix-dim);
            background: transparent;
            color: var(--matrix-green);
            font: 700 0.66rem 'IBM Plex Mono', monospace;
            letter-spacing: 0.06em;
            text-align: left;
            cursor: pointer;
        }
        .sm-runtime-btn:hover:not(:disabled),
        .sm-runtime-btn:focus-visible:not(:disabled),
        .sm-runtime-btn:active:not(:disabled) {
            background: var(--matrix-green);
            color: var(--void);
            border-color: var(--matrix-green);
            outline: none;
        }
        .sm-runtime-btn:disabled {
            opacity: 0.45;
            cursor: default;
        }
        .sm-runtime-tag {
            font-size: 0.54rem;
            font-weight: 400;
            letter-spacing: 0.02em;
            color: var(--matrix-dim);
            margin-top: 2px;
        }
        .sm-runtime-btn:hover:not(:disabled) .sm-runtime-tag,
        .sm-runtime-btn:focus-visible:not(:disabled) .sm-runtime-tag,
        .sm-runtime-btn:active:not(:disabled) .sm-runtime-tag {
            color: var(--void);
            opacity: 0.82;
        }
        .agent-indicator[data-update-ready="true"] {
            box-shadow: inset 0 -2px 0 #fff;
        }
        :root[data-theme="dark"] .agent-indicator[data-update-ready="true"] {
            box-shadow: inset 0 -2px 0 #5c5cff;
        }
        .agent-indicator:disabled {
            opacity: 0.65;
            cursor: wait;
        }
    `;
    document.head.append(style);
    const RUNTIME_CHOICES = [
        { id: 'agy', label: 'AGY' },
        { id: 'claude', label: 'CLAUDE' },
        { id: 'pi', label: 'PI' },
        { id: 'grok', label: 'GROK' },
        { id: 'heretic', label: 'HERETIC' },
    ];
    const claudeMenu = document.createElement('div');
    claudeMenu.className = 'sm-claude-menu';
    claudeMenu.id = 'claudeSessionMenu';
    claudeMenu.setAttribute('role', 'menu');
    claudeMenu.setAttribute('aria-label', 'Session actions');
    claudeMenu.innerHTML = `
        <button type="button" class="sm-claude-item" id="claudeMenuModel" role="menuitem">
            <span>MODEL &amp; EFFORT</span>
            <span class="sm-claude-sub">Change model or reasoning</span>
        </button>
        <button type="button" class="sm-claude-item" id="claudeMenuArtifacts" role="menuitem" hidden>
            <span>ARTIFACTS</span>
            <span class="sm-claude-sub">View &amp; review conversation artifacts</span>
        </button>
        <button type="button" class="sm-claude-item" id="claudeMenuRestart" role="menuitem">
            <span>RESTART SESSION</span>
            <span class="sm-claude-sub" id="claudeRestartSub">claude --yolo --resume</span>
        </button>
        <button type="button" class="sm-claude-item" id="claudeMenuRuntime" role="menuitem" aria-expanded="false">
            <span class="sm-runtime-row"><span>CHANGE RUNTIME</span><span class="sm-runtime-caret" id="claudeRuntimeCaret">▸</span></span>
            <span class="sm-claude-sub">Exit &amp; launch another CLI</span>
        </button>
        <div class="sm-runtime-choices" id="claudeRuntimeChoices" hidden></div>`;
    document.body.append(claudeMenu);
    const claudeMenuModel = claudeMenu.querySelector('#claudeMenuModel');
    const claudeMenuArtifacts = claudeMenu.querySelector('#claudeMenuArtifacts');
    const claudeMenuRestart = claudeMenu.querySelector('#claudeMenuRestart');
    const claudeRestartSub = claudeMenu.querySelector('#claudeRestartSub');
    const claudeMenuRuntime = claudeMenu.querySelector('#claudeMenuRuntime');
    const claudeRuntimeCaret = claudeMenu.querySelector('#claudeRuntimeCaret');
    const claudeRuntimeChoices = claudeMenu.querySelector('#claudeRuntimeChoices');
    const overlay = document.createElement('div');
    overlay.className = 'modal-overlay';
    overlay.id = 'sessionModelModal';
    overlay.innerHTML = `<section class="sm-dialog" role="dialog" aria-modal="true" aria-labelledby="smTitle" tabindex="-1">
        <div class="modal-header" id="smTitle">MODEL & EFFORT</div>
        <div class="sm-context"></div><div class="sm-body"></div>
        <p class="sm-error" role="alert"></p><div class="sm-note" aria-live="polite"></div>
        <div class="sm-actions"><button class="menu-btn sm-refresh" hidden>RELOAD</button><button class="menu-btn sm-cancel">CANCEL</button><button class="menu-btn sm-apply" hidden>APPLY</button></div>
    </section>`;
    document.body.append(overlay);
    const body = overlay.querySelector('.sm-body');
    const note = overlay.querySelector('.sm-note');
    const error = overlay.querySelector('.sm-error');
    const apply = overlay.querySelector('.sm-apply');
    const cancel = overlay.querySelector('.sm-cancel');
    const reload = overlay.querySelector('.sm-refresh');
    let target = '', menu = null, busy = false, failed = false, selectedModel = '', selectedEffort = 'default', query = '';
    let targetHost = '', recoveryMode = 'open';
    let sort = 'popular', showAll = false, rankings = null, rankingsPending = null, rankingsAt = 0;
    const OPENROUTER_TOP_MODELS = ['openrouter/auto', 'openrouter/free'];
    const isMultiStage = () => menu?.agent === 'hermes' || menu?.agent === 'pi';
    const isOpenRouter = () => isMultiStage() && menu.stage === 'model' && /—\s*OpenRouter\s*$/i.test(menu.title);
    const topModelRank = opt => {
        const idx = OPENROUTER_TOP_MODELS.indexOf(opt.id || opt.label);
        return idx === -1 ? OPENROUTER_TOP_MODELS.length : idx;
    };
    async function loadRankings() {
        if (rankings && Date.now() - rankingsAt < (rankings.available && !rankings.stale ? 3600000 : 60000)) return rankings;
        if (!rankingsPending) rankingsPending = (async () => {
            try {
                const response = await fetch('/api/openrouter-rankings', { signal: AbortSignal.timeout(15000) });
                if (!response.ok) throw new Error('Rankings unavailable');
                rankings = await response.json();
            } catch { rankings = { available: false }; }
            rankingsAt = Date.now();
            rankingsPending = null;
            return rankings;
        })();
        return rankingsPending;
    }
    const isOpen = () => overlay.classList.contains('show');
    function button(label, action, selected = false) {
        const b = document.createElement('button');
        b.type = 'button'; b.className = 'menu-btn sm-option'; b.textContent = label;
        b.setAttribute('aria-pressed', String(selected));
        b.addEventListener('click', action);
        return b;
    }
    function label(text) { const el = document.createElement('div'); el.className = 'sm-label'; el.textContent = text; body.append(el); }
    function dismiss() {
        overlay.classList.remove('show');
        agentIndicator.setAttribute('aria-expanded', 'false');
        menu = null;
        agentIndicator.focus();
    }
    async function requestMenu(actionName, extra = {}) {
        const response = await hostFetch('/api/session-model', {
            method: 'POST', redirect: 'manual', signal: AbortSignal.timeout(20000),
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ target, action: actionName, fingerprint: menu?.fingerprint || '', ...extra }),
        }, targetHost);
        // Access redirects otherwise turn into an opaque CORS "Failed to fetch".
        if (response.type === 'opaqueredirect' || [401, 403].includes(response.status)) {
            const error = new Error('Your sign-in may have expired. Reload the page to sign in again.');
            error.signIn = true;
            throw error;
        }
        if (!response.headers.get('content-type')?.includes('application/json')) {
            const error = new Error(`The server returned an unexpected response (${response.status}).`);
            error.connection = true;
            throw error;
        }
        const data = await response.json();
        if (!data.success) throw new Error(data.error || 'Could not change model settings.');
        return data;
    }
    const connectionError = e => e.connection || e.name === 'TypeError' || ['TimeoutError', 'AbortError'].includes(e.name);
    async function action(actionName, extra = {}) {
        if (busy) return;
        busy = true; failed = false; error.textContent = ''; reload.hidden = true;
        overlay.querySelectorAll('button').forEach(b => b.disabled = true);
        note.textContent = actionName === 'open' ? 'Reading this session’s model choices…' : 'Waiting for the CLI…';
        try {
            let data;
            try { data = await requestMenu(actionName, extra); }
            catch (e) {
                if (!connectionError(e) || actionName === 'inspect') throw e;
                note.textContent = 'Connection interrupted. Reading the current menu…';
                // Never replay Select or Apply: Hermes may already have acted.
                data = await requestMenu('inspect');
            }
            target = data.target;
            if (data.closed) {
                dismiss();
                if (data.applied) showStatus('MODEL SETTINGS APPLIED', 'success');
                else if (data.recovered) showStatus('CONNECTION RESTORED. PICKER CLOSED; CHECK SETTINGS IN THE TERMINAL.', 'error');
                captureOutput();
                return;
            }
            menu = data.menu;
            if (isMultiStage() && menu.stage === 'model' && !data.catalog_complete) {
                note.textContent = `Reading all models from ${menu.agent === 'pi' ? 'Pi' : 'Hermes'}…`;
                const catalog = await requestMenu('catalog');
                menu = catalog.menu;
            }
            if (menu.stage === 'provider') { query = ''; showAll = false; selectedModel = ''; }
            if (isMultiStage() && menu.stage === 'effort') {
                const m = menu.title.match(/Reasoning effort for\s+(.+)$/i);
                if (m) selectedModel = m[1].trim();
            }
            if (isOpenRouter()) {
                const existing = new Set(menu.options.map(opt => opt.id || opt.label));
                const pinned = OPENROUTER_TOP_MODELS.filter(id => !existing.has(id)).map(id => ({ id, label: id, description: '', efforts: [] }));
                if (pinned.length) menu.options = [...pinned, ...menu.options];
            }
            if (menu.agent === 'eunice') { selectedModel = menu.options[menu.cursor].id; selectedEffort = menu.effort || 'default'; }
            render();
        } catch (e) {
            failed = true;
            recoveryMode = e.signIn ? 'page' : connectionError(e) ? 'inspect' : 'open';
            error.textContent = connectionError(e) ? 'Connection lost while reading the model picker.' : e.message;
            note.textContent = recoveryMode === 'open' ? 'Check the terminal if the CLI changed while this picker was open.'
                : recoveryMode === 'page' ? 'After signing in, reopen the picker to read its current state.'
                : 'Reconnect to read the current state. If it still fails, refresh the page and sign in again.';
            reload.textContent = recoveryMode === 'page' ? 'RELOAD PAGE' : recoveryMode === 'inspect' ? 'RECONNECT' : 'RELOAD';
            reload.hidden = false;
            cancel.textContent = 'CLOSE';
        } finally {
            busy = false;
            overlay.querySelectorAll('button').forEach(b => b.disabled = failed && b !== cancel && b !== reload);
            if (['codex', 'hermes', 'pi'].includes(menu?.agent) && menu.stage !== 'effort') apply.disabled = true;
            if (isOpen() && !overlay.contains(document.activeElement)) overlay.querySelector('.sm-dialog').focus();
        }
    }
    function render() {
        body.replaceChildren();
        cancel.textContent = 'CANCEL';
        if (!menu) return;
        const eunice = menu.agent === 'eunice';
        const multiStage = isMultiStage();
        const efforts = menu.stage === 'effort';
        const openrouter = isOpenRouter();
        const searchable = eunice || (multiStage && menu.stage === 'model');
        label(multiStage && menu.stage === 'provider' ? 'PROVIDER' : (efforts ? menu.title.toUpperCase() : 'MODEL'));
        const tools = document.createElement('div'); tools.className = 'sm-search-tools';
        const count = document.createElement('div'); count.className = 'sm-results'; count.setAttribute('aria-live', 'polite');
        const source = document.createElement('div'); source.className = 'sm-ranking-source';
        if (searchable) {
            const filter = document.createElement('input');
            filter.className = 'rename-input sm-filter'; filter.placeholder = 'Filter models…'; filter.value = query;
            filter.type = 'search'; filter.autocomplete = 'off'; filter.spellcheck = false;
            filter.setAttribute('aria-label', 'Filter models');
            filter.addEventListener('input', () => { query = filter.value; showAll = false; paintOptions(); body.scrollTop = 0; });
            tools.append(filter);
            if (openrouter) {
                const ordering = document.createElement('select'); ordering.className = 'sm-sort';
                ordering.setAttribute('aria-label', 'Sort models');
                for (const [value, text] of [['popular', 'TOP USED · OpenRouter'], ['name', 'MODEL NAME · A–Z']]) {
                    const option = document.createElement('option'); option.value = value; option.textContent = text; ordering.append(option);
                }
                ordering.value = sort;
                ordering.addEventListener('change', () => { sort = ordering.value; showAll = false; paintOptions(); body.scrollTop = 0; });
                tools.append(ordering, source);
            }
            tools.append(count); body.append(tools);
        }
        const options = document.createElement('div'); options.className = 'sm-options';
        function paintOptions() {
            options.replaceChildren();
            const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
            let choices = menu.options.map((opt, index) => ({ opt, index }));
            if (searchable) choices = choices.filter(({ opt }) => terms.every(term =>
                `${opt.label} ${opt.id} ${opt.description}`.toLowerCase().includes(term)));
            const rank = opt => rankings?.ranks?.[opt.id || opt.label] || Infinity;
            if (openrouter) {
                choices.sort((a, b) => topModelRank(a.opt) - topModelRank(b.opt)
                    || (sort === 'popular' && rankings?.available ? rank(a.opt) - rank(b.opt) : 0)
                    || a.opt.label.localeCompare(b.opt.label) || a.index - b.index);
                tools.querySelector('option[value="popular"]').textContent = rankings && !rankings.available ? 'TOP USED unavailable · A–Z' : 'TOP USED · OpenRouter';
                source.replaceChildren();
                if (!rankings) source.textContent = 'Loading OpenRouter usage rankings…';
                else if (!rankings.available) source.textContent = 'Usage rankings unavailable · showing A–Z.';
                else {
                    const link = document.createElement('a'); link.href = 'https://openrouter.ai/rankings';
                    link.target = '_blank'; link.rel = 'noopener noreferrer'; link.textContent = 'OpenRouter';
                    source.append('Last 30 days by tokens. Source: ', link, `, as of ${rankings.as_of?.slice(0, 10) || 'unknown'}.${rankings.stale ? ' Cached; refresh unavailable.' : ''}`);
                    source.title = `Source: OpenRouter (openrouter.ai/rankings), as of ${rankings.as_of}. Usage: ${rankings.start_date} – ${rankings.end_date}.`;
                }
            }
            const visible = openrouter && !showAll ? choices.slice(0, 12) : choices;
            count.textContent = choices.length ? `${visible.length} of ${choices.length} matching models` : 'No matching models. Try another name.';
            visible.forEach(({ opt, index }) => {
                const row = button(opt.label, () => {
                    if (eunice) { selectedModel = opt.id; if (!opt.efforts.includes(selectedEffort)) selectedEffort = 'default'; render(); }
                    else {
                        if (multiStage && menu.stage === 'model') selectedModel = opt.id || opt.label;
                        action('select', multiStage && menu.stage === 'model' ? { model: opt.id || opt.label } : { index, ...(multiStage && selectedModel ? { model: selectedModel } : {}) });
                    }
                }, eunice ? opt.id === selectedModel : index === menu.cursor);
                const description = [opt.description, openrouter && rankings?.available && Number.isFinite(rank(opt)) ? `#${rank(opt)} in OpenRouter usage` : ''].filter(Boolean).join(' · ');
                if (description) { const desc = document.createElement('span'); desc.className = 'sm-description'; desc.textContent = description; row.append(desc); }
                row.disabled = busy || failed;
                options.append(row);
            });
            if (visible.length < choices.length) options.append(button(`SHOW ALL ${choices.length} MODELS`, () => { showAll = true; paintOptions(); }));
        }
        paintOptions();
        body.append(options);
        if (openrouter) {
            const renderedMenu = menu;
            loadRankings().then(() => { if (isOpen() && menu === renderedMenu && options.isConnected) paintOptions(); });
        }
        if (menu.agent === 'codex' || multiStage) {
            note.textContent = efforts ? 'Choose an effort, then Apply. Your conversation stays open.' : (multiStage && menu.stage === 'provider' ? 'Choose a provider to see its models.' : (multiStage ? 'Choose a model to continue. Models without reasoning controls apply immediately.' : 'Choose a model to see its supported effort levels.'));
            if (efforts || (menu.agent === 'pi' && menu.stage === 'model')) body.append(button('← BACK', () => action('back')));
        } else {
            label('EFFORT');
            const controls = document.createElement('div'); controls.className = 'sm-effort';
            if (eunice) {
                const opt = menu.options.find(m => m.id === selectedModel);
                opt.efforts.forEach(effort => { const b = button(effort.toUpperCase(), () => { selectedEffort = effort; render(); }, effort === selectedEffort); b.style.width = 'auto'; controls.append(b); });
                if (opt.efforts.length === 1) { const hint = document.createElement('span'); hint.className = 'sm-description'; hint.textContent = 'This provider controls effort automatically.'; controls.append(hint); }
            } else if (menu.adjustable) {
                const lower = button('− LESS', () => action('effort', { delta: -1 })); lower.style.width = 'auto';
                const value = document.createElement('span'); value.className = 'sm-effort-value'; value.textContent = (menu.effort || 'default').toUpperCase(); value.setAttribute('aria-live', 'polite');
                const higher = button('+ MORE', () => action('effort', { delta: 1 })); higher.style.width = 'auto';
                controls.append(lower, value, higher);
            } else { controls.textContent = 'This model has no adjustable effort.'; controls.classList.add('sm-description'); }
            body.append(controls);
            note.textContent = multiStage && menu.stage === 'provider' ? 'Choose a provider to see its models.' : (menu.agent === 'claude' && !menu.session_only ? 'This CLI version also saves the selection as its default.' : 'Applies to this session. Your conversation stays open.');
        }
        apply.hidden = false;
        apply.disabled = ['codex', 'hermes', 'pi'].includes(menu.agent) && !efforts;
    }
    let restarting = false, switching = false;
    const hostAgentCache = new Map();
    const sessionActionBusy = () => restarting || switching;
    const isClaudeMenuOpen = () => claudeMenu.classList.contains('show');
    function currentSessionAgent() {
        if (agentIndicator.dataset.agent) return agentIndicator.dataset.agent;
        const m = agentIndicator.textContent.trim().match(/^(CLAUDE|CODEX|AGY|EUNICE|HERMES|HERETIC|PI|GROK)\b/i);
        return m ? m[1].toLowerCase() : '';
    }
    const isClaudeSession = () => currentSessionAgent() === 'claude';
    async function ensureHostAgents(host) {
        if (typeof nwCapabilities !== 'undefined' && nwCapabilities.has(host)) {
            return nwCapabilities.get(host);
        }
        if (hostAgentCache.has(host)) return hostAgentCache.get(host);
        try {
            const res = await hostFetch('/api/agents', { signal: AbortSignal.timeout(8000) }, host);
            if (res.ok && res.headers.get('content-type')?.includes('application/json')) {
                const data = await res.json();
                if (Array.isArray(data.agents)) {
                    hostAgentCache.set(host, data.agents);
                    return data.agents;
                }
            }
        } catch (_) {}
        return null;
    }
    function knownHostAgents(host) {
        if (typeof nwCapabilities !== 'undefined' && nwCapabilities.has(host)) {
            return nwCapabilities.get(host);
        }
        return hostAgentCache.get(host) || null;
    }
    function positionClaudeMenu() {
        const rect = agentIndicator.getBoundingClientRect();
        const menuRect = claudeMenu.getBoundingClientRect();
        const width = menuRect.width || Math.min(252, window.innerWidth - 12);
        const height = menuRect.height || 96;
        const left = Math.max(6, Math.min(rect.right - width, window.innerWidth - width - 6));
        const below = rect.bottom + 4;
        const top = below + height <= window.innerHeight - 6
            ? below
            : Math.max(6, rect.top - height - 4);
        claudeMenu.style.left = `${Math.round(left)}px`;
        claudeMenu.style.top = `${Math.round(top)}px`;
    }
    function renderRuntimeChoices() {
        const cur = currentSessionAgent();
        const host = windowInfo(sessionSelect.value).host;
        const installed = knownHostAgents(host);
        claudeRuntimeChoices.replaceChildren();
        for (const runtime of RUNTIME_CHOICES) {
            const isCurrent = runtime.id === cur;
            const unavailable = Array.isArray(installed) && !installed.includes(runtime.id);
            const btn = document.createElement('button');
            btn.type = 'button';
            btn.className = 'sm-runtime-btn';
            btn.dataset.runtime = runtime.id;
            btn.setAttribute('role', 'menuitem');
            if (isCurrent) btn.setAttribute('aria-current', 'true');
            btn.disabled = isCurrent || unavailable;
            if (unavailable) btn.title = `Not installed on ${hostLabel(host)}`;
            const name = document.createElement('span');
            name.textContent = runtime.label;
            const tag = document.createElement('span');
            tag.className = 'sm-runtime-tag';
            tag.textContent = isCurrent ? 'current' : (unavailable ? 'unavailable' : 'switch');
            btn.append(name, tag);
            btn.addEventListener('click', () => changeRuntimeSession(runtime.id));
            claudeRuntimeChoices.append(btn);
        }
    }
    function setRuntimeChoicesOpen(open, restoreRuntimeFocus = false) {
        claudeRuntimeChoices.hidden = !open;
        claudeMenuRuntime.setAttribute('aria-expanded', String(open));
        claudeRuntimeCaret.textContent = open ? '▾' : '▸';
        if (open) {
            renderRuntimeChoices();
            positionClaudeMenu();
            const first = claudeRuntimeChoices.querySelector('button:not(:disabled)');
            if (first) first.focus({ preventScroll: true });
            const host = windowInfo(sessionSelect.value).host;
            if (!knownHostAgents(host)) {
                ensureHostAgents(host).then(agents => {
                    if (agents && isClaudeMenuOpen() && !claudeRuntimeChoices.hidden && windowInfo(sessionSelect.value).host === host) {
                        renderRuntimeChoices();
                        positionClaudeMenu();
                    }
                });
            }
        } else {
            if (isClaudeMenuOpen()) positionClaudeMenu();
            if (restoreRuntimeFocus) claudeMenuRuntime.focus({ preventScroll: true });
        }
    }
    function closeClaudeMenu(restoreFocus = false) {
        if (!isClaudeMenuOpen()) return;
        setRuntimeChoicesOpen(false);
        claudeMenu.classList.remove('show');
        if (!isOpen()) agentIndicator.setAttribute('aria-expanded', 'false');
        if (restoreFocus) agentIndicator.focus();
    }
    function openClaudeMenu() {
        const cur = currentSessionAgent();
        const restartable = cur === 'claude' || cur === 'pi';
        claudeMenuArtifacts.hidden = cur !== 'agy' || typeof window.openAgyArtifacts !== 'function';
        claudeMenuRestart.hidden = !restartable;
        if (cur === 'claude') {
            claudeRestartSub.textContent = agentIndicator.dataset.updateReady === 'true'
                ? 'Update installed · exit & resume'
                : 'claude --yolo --resume';
        } else if (cur === 'pi') {
            claudeRestartSub.textContent = 'pi --session-id · exit & resume';
        }
        setRuntimeChoicesOpen(false);
        claudeMenu.classList.add('show');
        agentIndicator.setAttribute('aria-expanded', 'true');
        positionClaudeMenu();
        claudeMenuModel.focus({ preventScroll: true });
    }
    function openModelPicker() {
        if (isOpen() || sessionActionBusy()) return;
        closeClaudeMenu(false);
        const info = windowInfo(sessionSelect.value);
        targetHost = info.host; target = info.window_id || info.nativeTarget;
        menu = null; selectedModel = ''; query = ''; sort = 'popular'; showAll = false; failed = false; recoveryMode = 'open';
        body.replaceChildren(); error.textContent = ''; apply.hidden = true;
        overlay.querySelector('.sm-context').textContent = sessionSelect.selectedOptions[0]?.textContent || target;
        overlay.classList.add('show'); agentIndicator.setAttribute('aria-expanded', 'true');
        overlay.querySelector('.sm-dialog').focus();
        action('open');
    }
    async function restartClaudeSession() {
        if (sessionActionBusy() || busy) return;
        const selectedKey = sessionSelect.value;
        if (!selectedKey) return;
        const prevAgent = currentSessionAgent() === 'pi' ? 'pi' : 'claude';
        const agentUpper = prevAgent === 'pi' ? 'PI' : 'CLAUDE';
        const agentTitle = prevAgent === 'pi' ? 'Pi' : 'Claude';
        const info = windowInfo(selectedKey);
        const restartHost = info.host;
        const restartTarget = info.window_id || info.nativeTarget;
        restarting = true;
        agentIndicator.dataset.restartingTarget = selectedKey;
        agentIndicator.disabled = true;
        agentIndicator.textContent = 'RESTARTING…';
        showStatus(`RESTARTING ${agentUpper}…`, 'success');
        try {
            const response = await hostFetch('/api/session-model', {
                method: 'POST', redirect: 'manual', signal: AbortSignal.timeout(35000),
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ target: restartTarget, action: 'restart' }),
            }, restartHost);
            if (response.type === 'opaqueredirect' || [401, 403].includes(response.status)) {
                throw new Error('Your sign-in may have expired. Reload the page to sign in again.');
            }
            if (!response.headers.get('content-type')?.includes('application/json')) {
                throw new Error(`The server returned an unexpected response (${response.status}).`);
            }
            const data = await response.json();
            if (!data.success) throw new Error(data.error || `Could not restart ${agentTitle} session.`);
            const shortId = data.session_id ? ` (${String(data.session_id).slice(0, 8)})` : '';
            showStatus(`${agentUpper} RESTARTED${shortId}`, 'success');
        } catch (e) {
            showStatus(e.message || `${agentUpper} RESTART FAILED`, 'error');
        } finally {
            restarting = false;
            delete agentIndicator.dataset.restartingTarget;
            agentIndicator.disabled = false;
            if (sessionSelect.value === selectedKey) {
                if (typeof updateAgentIndicator === 'function') updateAgentIndicator(prevAgent);
                else agentIndicator.textContent = `${agentUpper} ▾`;
            }
            captureOutput();
        }
    }
    async function changeRuntimeSession(nextAgent) {
        if (sessionActionBusy() || busy) return;
        const selectedKey = sessionSelect.value;
        if (!selectedKey) return;
        const prevAgent = currentSessionAgent();
        const destLabel = RUNTIME_CHOICES.find(r => r.id === nextAgent)?.label || nextAgent.toUpperCase();
        const info = windowInfo(selectedKey);
        const switchHost = info.host;
        const switchTarget = info.window_id || info.nativeTarget;
        closeClaudeMenu(false);
        switching = true;
        let switchedOk = false;
        agentIndicator.dataset.switchingTarget = selectedKey;
        agentIndicator.dataset.switchingAgent = nextAgent;
        agentIndicator.disabled = true;
        agentIndicator.textContent = 'SWITCHING…';
        showStatus(`SWITCHING TO ${destLabel}…`, 'success');
        try {
            const response = await hostFetch('/api/session-model', {
                method: 'POST', redirect: 'manual', signal: AbortSignal.timeout(40000),
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ target: switchTarget, action: 'change_runtime', agent: nextAgent }),
            }, switchHost);
            if (response.type === 'opaqueredirect' || [401, 403].includes(response.status)) {
                throw new Error('Your sign-in may have expired. Reload the page to sign in again.');
            }
            if (!response.headers.get('content-type')?.includes('application/json')) {
                throw new Error(`The server returned an unexpected response (${response.status}).`);
            }
            const data = await response.json();
            if (!data.success) throw new Error(data.error || `Could not switch runtime to ${destLabel}.`);
            switchedOk = true;
            showStatus(`SWITCHED TO ${destLabel}`, 'success');
        } catch (e) {
            showStatus(e.message || `SWITCH TO ${destLabel} FAILED`, 'error');
        } finally {
            switching = false;
            delete agentIndicator.dataset.switchingTarget;
            delete agentIndicator.dataset.switchingAgent;
            agentIndicator.disabled = false;
            if (sessionSelect.value === selectedKey) {
                const badgeAgent = switchedOk ? nextAgent : prevAgent;
                if (typeof updateAgentIndicator === 'function') updateAgentIndicator(badgeAgent || null);
                else if (badgeAgent) {
                    agentIndicator.dataset.agent = badgeAgent;
                    agentIndicator.textContent = `${badgeAgent.toUpperCase()} ▾`;
                }
            }
            captureOutput();
        }
    }
    claudeMenuModel.addEventListener('click', () => openModelPicker());
    claudeMenuArtifacts.addEventListener('click', () => {
        closeClaudeMenu(false);
        if (typeof window.openAgyArtifacts === 'function') window.openAgyArtifacts();
    });
    claudeMenuRestart.addEventListener('click', () => { closeClaudeMenu(false); restartClaudeSession(); });
    claudeMenuRuntime.addEventListener('click', () => setRuntimeChoicesOpen(claudeRuntimeChoices.hidden));
    agentIndicator.addEventListener('click', () => {
        if (isOpen() || sessionActionBusy()) return;
        if (isClaudeMenuOpen()) closeClaudeMenu(true);
        else openClaudeMenu();
    });
    sessionSelect.addEventListener('change', () => {
        closeClaudeMenu(false);
        agentIndicator.disabled =
            (restarting && agentIndicator.dataset.restartingTarget === sessionSelect.value) ||
            (switching && agentIndicator.dataset.switchingTarget === sessionSelect.value);
    });
    window.addEventListener('resize', () => { if (isClaudeMenuOpen()) positionClaudeMenu(); });
    document.addEventListener('pointerdown', e => {
        if (isClaudeMenuOpen() && !claudeMenu.contains(e.target) && !agentIndicator.contains(e.target)) {
            closeClaudeMenu(false);
        }
    }, true);
    cancel.addEventListener('click', () => { if (!busy) { if (failed || !menu) dismiss(); else action('cancel'); } });
    reload.addEventListener('click', () => recoveryMode === 'page' ? window.location.reload() : action(recoveryMode));
    apply.addEventListener('click', () => action('apply',
        menu?.agent === 'eunice' ? { model: selectedModel, effort: selectedEffort }
        : isMultiStage() && selectedModel ? { model: selectedModel, effort: menu.options[menu.cursor]?.id || menu.options[menu.cursor]?.label || '' }
        : {}));
    overlay.addEventListener('click', e => { if (e.target === overlay) cancel.click(); });
    document.addEventListener('focusin', e => {
        if (isOpen() && !overlay.contains(e.target)) overlay.querySelector('.sm-dialog').focus();
    });
    // Own keyboard input before the terminal's prefix/shortcut handlers see it.
    document.addEventListener('keydown', e => {
        if (isClaudeMenuOpen()) {
            e.stopImmediatePropagation();
            if (e.key === 'Escape') {
                e.preventDefault();
                if (!claudeRuntimeChoices.hidden) setRuntimeChoicesOpen(false, true);
                else closeClaudeMenu(true);
                return;
            }
            if (['ArrowDown', 'ArrowUp', 'Tab'].includes(e.key)) {
                e.preventDefault();
                const items = [...claudeMenu.querySelectorAll('button:not(:disabled)')]
                    .filter(el => !el.hidden && !el.closest('[hidden]'));
                if (!items.length) return;
                const cur = items.indexOf(document.activeElement);
                const dir = (e.key === 'ArrowUp' || (e.key === 'Tab' && e.shiftKey)) ? -1 : 1;
                const next = cur < 0 ? 0 : (cur + dir + items.length) % items.length;
                items[next].focus({ preventScroll: true });
            }
            return;
        }
        if (!isOpen()) return;
        e.stopImmediatePropagation();
        if (e.key === 'Escape') { e.preventDefault(); cancel.click(); }
        if (e.key === 'Tab') {
            const focusable = [...overlay.querySelectorAll('button:not(:disabled):not([hidden]), input, select, a[href]')];
            if (!focusable.length) { e.preventDefault(); return; }
            const index = focusable.indexOf(document.activeElement);
            if (e.shiftKey && index <= 0) { e.preventDefault(); focusable.at(-1).focus(); }
            else if (!e.shiftKey && (index < 0 || index === focusable.length - 1)) { e.preventDefault(); focusable[0].focus(); }
        }
    }, true);
})();
