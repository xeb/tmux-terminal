// Isolated UI tests; no real terminal sessions or OpenRouter requests.
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { chromium } = require('playwright');

async function setup(t, viewport, available = true, failures = {}) {
    const browser = await chromium.launch({ executablePath: '/usr/bin/google-chrome', args: ['--no-sandbox'] });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport });
    const errors = [], requests = [];
    page.on('pageerror', e => errors.push(e.message));
    const models = Array.from({ length: 50 }, (_, i) => ({ id: `provider/model-${String(i).padStart(2, '0')}`, label: `provider/model-${String(i).padStart(2, '0')}`, description: '', efforts: [] }));
    models[48] = { ...models[48], id: 'z-ai/glm-5.3-flash', label: 'z-ai/glm-5.3-flash' };
    const provider = { agent: 'hermes', stage: 'provider', title: 'Select provider', cursor: 0, options: [{ label: 'OpenRouter (50 models)' }] };
    const model = { agent: 'hermes', stage: 'model', title: '⚙ Model Picker — OpenRouter', cursor: 3, options: models };
    const effort = { agent: 'hermes', stage: 'effort', title: 'Reasoning effort', cursor: 0, options: ['low', 'high', 'Keep current effort'].map(label => ({ label })) };
    let current = provider;
    await page.route('http://picker.test/**', route => {
        const endpoint = new URL(route.request().url()).pathname;
        if (endpoint.startsWith('/fonts/')) return route.fulfill({ path: `static${endpoint}` });
        if (endpoint === '/') return route.fulfill({ contentType: 'text/html', body: '<button id="agentIndicator">HERMES</button><select id="sessionSelect"><option value="vade::0::@3">Test</option></select>' });
        if (endpoint === '/api/hosts') return route.fulfill({ json: { default_host: 'local', hosts: [{ id: 'local' }, { id: 'vade' }] } });
        if (endpoint === '/api/openrouter-rankings') return route.fulfill({ json: { available, ranks: { [models[40].id]: 1, [models[25].id]: 2 }, as_of: '2026-10-01T00:00:00Z', start_date: '2026-09-01', end_date: '2026-09-30' } });
        assert.equal(endpoint, '/api/session-model');
        const request = route.request().postDataJSON(); requests.push(request);
        assert.equal(route.request().headers()['x-tmux-host'], 'vade', 'host stays pinned after the server returns a pane ID');
        assert.equal(request.target, requests.length === 1 ? '@3' : '%1');
        if (failures.auth && request.action === failures.auth) return route.fulfill({ status: 302, headers: { location: 'https://login.test/' } });
        if (request.action === 'open') current = provider;
        else if (request.action === 'catalog') return route.fulfill({ json: { success: true, target: '%1', catalog_complete: true, menu: { ...model, fingerprint: 'model' } } });
        else if (request.action === 'inspect') {
            if (failures.offline) return route.abort('failed');
            return route.fulfill({ json: current ? { success: true, target: '%1', menu: { ...current, fingerprint: current.stage } }
                : { success: true, target: '%1', closed: true, recovered: true } });
        }
        else if (request.action === 'back') current = model;
        else if (request.action === 'select') {
            if (current.stage === 'provider') current = model;
            else if (current.stage === 'model') current = effort;
            else current = { ...effort, cursor: request.index };
        } else if (['cancel', 'apply'].includes(request.action)) {
            current = null;
            if (failures.drop === request.action) { delete failures.drop; return route.abort('failed'); }
            return route.fulfill({ json: { success: true, target: '%1', closed: true, applied: request.action === 'apply' } });
        }
        if (failures.drop === request.action) { delete failures.drop; return route.abort('failed'); }
        return route.fulfill({ json: { success: true, target: '%1', menu: { ...current, options: current.stage === 'model' ? current.options.slice(0, 12) : current.options, fingerprint: current.stage } } });
    });
    await page.goto('http://picker.test/');
    await page.addStyleTag({ content: fs.readFileSync('static/app.css', 'utf8') });
    await page.addScriptTag({ content: 'const agentIndicator = document.getElementById("agentIndicator"), sessionSelect = document.getElementById("sessionSelect"); const allWindows = [{target: "vade::0::@3", host: "vade", window_id: "@3", nativeTarget: "0:1"}]; const notices = []; function showStatus(text) { notices.push(text); } function captureOutput() {}' });
    await page.addScriptTag({ path: 'static/hosts.js' });
    await page.addScriptTag({ path: 'static/session-model.js' });
    await page.locator('#agentIndicator').click();
    await page.locator('#claudeMenuModel').click();
    await page.getByRole('button', { name: /OpenRouter/ }).click();
    await page.waitForFunction(() => {
        const source = document.querySelector('.sm-ranking-source');
        return source && !source.textContent.startsWith('Loading');
    });
    return { page, requests, errors };
}

test('lost Select and Apply responses recover by inspecting without repeating changes', async t => {
    const failures = {};
    const { page, requests, errors } = await setup(t, { width: 390, height: 844 }, true, failures);
    failures.drop = 'select';
    await page.locator('.sm-options .sm-option').first().click();
    await page.getByRole('button', { name: 'Keep current effort', exact: true }).waitFor();
    assert.deepEqual(requests.slice(-2).map(r => r.action), ['select', 'inspect']);
    failures.drop = 'apply';
    await page.getByRole('button', { name: 'APPLY', exact: true }).click();
    await page.locator('#sessionModelModal').waitFor({ state: 'hidden' });
    assert.deepEqual(requests.slice(-2).map(r => r.action), ['apply', 'inspect']);
    assert.equal(await page.evaluate(() => notices.some(n => n.includes('MODEL SETTINGS APPLIED'))), false, 'lost response does not claim success');
    assert.deepEqual(errors, []);
});

test('sign-in redirects offer a page reload instead of a generic fetch error', async t => {
    const failures = {};
    const { page, requests, errors } = await setup(t, { width: 390, height: 844 }, true, failures);
    failures.auth = 'select';
    await page.locator('.sm-options .sm-option').first().click();
    await page.getByRole('button', { name: 'RELOAD PAGE', exact: true }).waitFor();
    assert.match(await page.locator('.sm-error').textContent(), /sign-in may have expired/);
    assert.equal(requests.at(-1).action, 'select');
    assert.deepEqual(errors, []);
});

test('persistent connection loss offers read-only Reconnect', async t => {
    const failures = {};
    const { page, requests, errors } = await setup(t, { width: 390, height: 844 }, true, failures);
    failures.drop = 'select'; failures.offline = true;
    await page.locator('.sm-options .sm-option').first().click();
    await page.getByRole('button', { name: 'RECONNECT', exact: true }).waitFor();
    assert.match(await page.locator('.sm-error').textContent(), /Connection lost/);
    assert.doesNotMatch(await page.locator('.sm-note').textContent(), /CLI changed/);
    failures.offline = false;
    await page.getByRole('button', { name: 'RECONNECT', exact: true }).click();
    await page.getByRole('button', { name: 'Keep current effort', exact: true }).waitFor();
    assert.deepEqual(requests.slice(-3).map(r => r.action), ['select', 'inspect', 'inspect']);
    assert.deepEqual(errors, []);
});

for (const viewport of [{ width: 1280, height: 900 }, { width: 390, height: 844 }]) {
    test(`Hermes search, usage ordering and native effort selection at ${viewport.width}px`, async t => {
        const { page, requests, errors } = await setup(t, viewport);
        const rows = page.locator('.sm-options .sm-option');
        const filter = page.getByRole('searchbox', { name: 'Filter models' });
        assert.equal(await rows.nth(0).textContent(), 'openrouter/auto');
        assert.equal(await rows.nth(1).textContent(), 'openrouter/free');
        assert.match(await rows.nth(2).textContent(), /^provider\/model-40/);
        assert.equal(await rows.count(), 13, '12 models and Show all');
        await page.getByRole('button', { name: 'SHOW ALL 52 MODELS' }).click();
        assert.equal(await rows.count(), 52);
        await page.getByRole('combobox', { name: 'Sort models' }).selectOption('name');
        assert.equal(await rows.nth(0).textContent(), 'openrouter/auto');
        assert.equal(await rows.nth(1).textContent(), 'openrouter/free');
        assert.match(await rows.nth(2).textContent(), /^provider\/model-00/);
        await page.getByRole('combobox', { name: 'Sort models' }).selectOption('popular');
        await filter.fill('PROVIDER 25');
        assert.equal(await rows.count(), 1);
        assert.equal(await filter.evaluate(el => el === document.activeElement), true);
        if (viewport.width === 390) {
            // Mobile keyboards shrink the visual viewport, while CSS media
            // queries can still see the original layout viewport height.
            await page.evaluate(() => document.documentElement.style.setProperty('--app-height', '400px'));
            const row = await rows.first().boundingBox();
            const tools = await page.locator('.sm-search-tools').boundingBox();
            const actions = await page.locator('.sm-actions').boundingBox();
            assert.ok(row.y >= tools.y + tools.height && row.y + row.height <= actions.y, 'matching model stays visible above the phone keyboard');
            if (process.env.MODEL_PICKER_SCREENSHOT) await page.screenshot({ path: process.env.MODEL_PICKER_SCREENSHOT });
        }
        await rows.first().click();
        await page.getByRole('button', { name: 'Keep current effort', exact: true }).waitFor();
        assert.equal(requests.at(-1).model, 'provider/model-25', 'uses exact model ID after sorting/filtering');
        assert.equal(requests.at(-1).target, '%1', 'keeps pane pinned');
        assert.equal(await filter.count(), 0, 'effort menu is not filtered');
        await page.getByRole('button', { name: '← BACK' }).click();
        await filter.waitFor();
        assert.equal(await filter.inputValue(), 'PROVIDER 25', 'search survives Back');
        await filter.fill('no-such-model');
        assert.equal(await rows.count(), 0);
        assert.match(await page.locator('.sm-results').textContent(), /No matching models/);
        await filter.fill('');
        assert.equal(await rows.nth(0).textContent(), 'openrouter/auto');
        assert.equal(await rows.nth(1).textContent(), 'openrouter/free');
        assert.match(await rows.nth(2).textContent(), /^provider\/model-40/);
        await rows.nth(2).click();
        await page.getByRole('button', { name: 'Keep current effort', exact: true }).waitFor();
        assert.equal(requests.at(-1).model, 'provider/model-40');
        await page.getByRole('button', { name: 'high', exact: true }).click();
        await page.waitForFunction(() => [...document.querySelectorAll('.sm-option')].some(el => el.textContent === 'high' && el.getAttribute('aria-pressed') === 'true'));
        assert.equal(requests.at(-1).index, 1);
        await page.getByRole('button', { name: 'APPLY', exact: true }).click();
        await page.locator('#sessionModelModal').waitFor({ state: 'hidden' });
        assert.equal(requests.at(-1).action, 'apply');
        assert.deepEqual(errors, []);
    });
}

test('unavailable rankings leave search usable and state the alphabetical fallback', async t => {
    const { page, errors } = await setup(t, { width: 390, height: 600 }, false);
    assert.match(await page.locator('.sm-ranking-source').textContent(), /unavailable.*A–Z/);
    await page.getByRole('searchbox').fill('49');
    assert.equal(await page.locator('.sm-options .sm-option').count(), 1);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    await page.getByRole('button', { name: 'CANCEL', exact: true }).click();
    await page.locator('#sessionModelModal').waitFor({ state: 'hidden' });
    assert.deepEqual(errors, []);
});

test('GLM is searchable beyond the first native viewport and the top-used shortlist', async t => {
    const { page, requests } = await setup(t, { width: 390, height: 844 });
    assert.ok(requests.some(r => r.action === 'catalog'));
    await page.getByRole('searchbox').fill('glm');
    const row = page.getByRole('button', { name: 'z-ai/glm-5.3-flash', exact: true });
    await row.click();
    await page.getByRole('button', { name: 'Keep current effort', exact: true }).waitFor();
    assert.equal(requests.at(-1).model, 'z-ai/glm-5.3-flash');
});

test('CLI badge opens session dropdown with Model & effort, Change runtime, and Claude/Pi Restart session', async t => {
    const browser = await chromium.launch({ executablePath: '/usr/bin/google-chrome', args: ['--no-sandbox'] });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 320, height: 568 } });
    const errors = [], requests = [];
    page.on('pageerror', e => errors.push(e.message));
    let releaseRestart, releaseSwitch;
    await page.route('http://picker.test/**', async route => {
        const endpoint = new URL(route.request().url()).pathname;
        if (endpoint.startsWith('/fonts/')) return route.fulfill({ path: `static${endpoint}` });
        if (endpoint === '/') return route.fulfill({
            contentType: 'text/html',
            body: '<div class="session-bar" style="justify-content:flex-end"><button id="agentIndicator" class="agent-indicator" data-agent="claude" data-update-ready="true">CLAUDE ▾</button><select id="sessionSelect"><option value="vade::0::@3">body</option></select></div>',
        });
        if (endpoint === '/api/hosts') return route.fulfill({ json: { default_host: 'local', hosts: [{ id: 'local' }, { id: 'vade' }] } });
        if (endpoint === '/api/agents') return route.fulfill({ json: { agents: ['agy', 'claude'] } });
        assert.equal(endpoint, '/api/session-model');
        const request = route.request().postDataJSON();
        requests.push({ host: route.request().headers()['x-tmux-host'], ...request });
        if (request.action === 'restart') {
            await new Promise(resolve => { releaseRestart = resolve; });
            return route.fulfill({
                json: {
                    success: true,
                    target: '%23',
                    closed: true,
                    restarted: true,
                    session_id: '4525795a-945c-4b61-ac87-be1e43ef2d66',
                    command: 'claude --yolo --resume 4525795a-945c-4b61-ac87-be1e43ef2d66',
                },
            });
        }
        if (request.action === 'change_runtime') {
            await new Promise(resolve => { releaseSwitch = resolve; });
            return route.fulfill({
                json: {
                    success: true,
                    target: '%23',
                    closed: true,
                    switched: true,
                    agent: request.agent,
                    command: request.agent === 'agy' ? 'agy --dangerously-skip-permissions' : 'claude --dangerously-skip-permissions',
                },
            });
        }
        if (request.action === 'open') {
            return route.fulfill({
                json: {
                    success: true,
                    target: '%23',
                    menu: { agent: 'claude', stage: 'model', title: 'Select model', cursor: 0, adjustable: true, effort: 'high', session_only: true, fingerprint: 'claude-fp', options: [{ label: 'Opus 4.7', description: 'Most capable' }] },
                },
            });
        }
        return route.fulfill({ json: { success: true, target: '%23', closed: true } });
    });
    await page.goto('http://picker.test/');
    await page.addStyleTag({ content: fs.readFileSync('static/app.css', 'utf8') });
    await page.addScriptTag({ content: 'const agentIndicator = document.getElementById("agentIndicator"), sessionSelect = document.getElementById("sessionSelect"); const allWindows = [{target: "vade::0::@3", host: "vade", window_id: "@3", nativeTarget: "0:1"}]; const notices = []; let captures = 0; function showStatus(text, type) { notices.push({ text, type }); } function captureOutput() { captures++; }' });
    await page.addScriptTag({ path: 'static/hosts.js' });
    await page.addScriptTag({ path: 'static/session-model.js' });

    await page.locator('#agentIndicator').click();
    await page.locator('#claudeSessionMenu.show').waitFor();
    assert.equal(await page.locator('#claudeMenuRestart').isVisible(), true);
    assert.equal(await page.locator('#claudeMenuRuntime').isVisible(), true);
    assert.match(await page.locator('#claudeRestartSub').textContent(), /Update installed/);

    await page.locator('#claudeMenuRuntime').click();
    await page.locator('#claudeRuntimeChoices').waitFor({ state: 'visible' });
    await page.waitForFunction(() => document.querySelector('#claudeRuntimeChoices button[data-runtime="pi"]')?.disabled === true);
    const box = await page.locator('#claudeSessionMenu').boundingBox();
    assert.ok(box.x >= 0 && box.x + box.width <= 320, `expanded dropdown fits 320px width: ${JSON.stringify(box)}`);
    assert.ok(box.y >= 0 && box.y + box.height <= 568, `expanded dropdown fits 568px height: ${JSON.stringify(box)}`);
    assert.equal(await page.locator('#claudeRuntimeChoices button[data-runtime="claude"]').isDisabled(), true, 'current runtime is disabled');
    assert.equal(await page.locator('#claudeRuntimeChoices button[data-runtime="agy"]').isDisabled(), false, 'AGY is enabled');
    assert.equal(await page.locator('#claudeRuntimeChoices button[data-runtime="pi"]').isDisabled(), true, 'uninstalled runtime on host is disabled');
    assert.equal(await page.locator('#claudeRuntimeChoices button[data-runtime="grok"]').isDisabled(), true, 'uninstalled Grok runtime on host is disabled');
    assert.equal(await page.locator('#claudeRuntimeChoices button[data-runtime="heretic"]').isDisabled(), true, 'uninstalled Heretic runtime on host is disabled');
    assert.equal(await page.locator('#claudeRuntimeChoices button[data-runtime="hermes"]').count(), 0, 'Hermes is removed from runtime choices');

    // Escape once collapses Change runtime; Escape again closes the dropdown.
    await page.keyboard.press('Escape');
    await page.locator('#claudeRuntimeChoices').waitFor({ state: 'hidden' });
    assert.equal(await page.locator('#claudeSessionMenu').isVisible(), true);
    await page.keyboard.press('Escape');
    await page.locator('#claudeSessionMenu').waitFor({ state: 'hidden' });
    assert.equal(requests.length, 0);

    await page.locator('#agentIndicator').click();
    await page.locator('#claudeMenuModel').click();
    await page.locator('#sessionModelModal.show').waitFor();
    assert.equal(requests.at(-1).action, 'open');
    await page.getByRole('button', { name: 'CANCEL', exact: true }).click();
    await page.locator('#sessionModelModal').waitFor({ state: 'hidden' });

    await page.locator('#agentIndicator').click();
    await page.locator('#claudeMenuRestart').click();
    await page.waitForFunction(() => document.getElementById('agentIndicator').disabled && document.getElementById('agentIndicator').textContent === 'RESTARTING…');
    releaseRestart();
    await page.waitForFunction(() => !document.getElementById('agentIndicator').disabled && notices.some(n => n.text === 'CLAUDE RESTARTED (4525795a)'));
    assert.deepEqual(requests.at(-1), { host: 'vade', target: '@3', action: 'restart' });
    assert.equal(await page.locator('#agentIndicator').textContent(), 'CLAUDE ▾');

    // Switch runtime from Claude to AGY
    await page.locator('#agentIndicator').click();
    await page.locator('#claudeMenuRuntime').click();
    await page.locator('#claudeRuntimeChoices button[data-runtime="agy"]').click();
    await page.waitForFunction(() => document.getElementById('agentIndicator').disabled && document.getElementById('agentIndicator').textContent === 'SWITCHING…');
    releaseSwitch();
    await page.waitForFunction(() => !document.getElementById('agentIndicator').disabled && notices.some(n => n.text === 'SWITCHED TO AGY'));
    assert.deepEqual(requests.at(-1), { host: 'vade', target: '@3', action: 'change_runtime', agent: 'agy' });
    assert.equal(await page.locator('#agentIndicator').textContent(), 'AGY ▾');
    assert.equal(await page.locator('#agentIndicator').getAttribute('data-agent'), 'agy');

    // On AGY, Restart session is hidden while Change runtime allows switching back to Claude
    await page.locator('#agentIndicator').click();
    await page.locator('#claudeSessionMenu.show').waitFor();
    assert.equal(await page.locator('#claudeMenuRestart').isVisible(), false, 'Restart session is hidden on non-Claude/Pi sessions');
    await page.locator('#claudeMenuRuntime').click();
    assert.equal(await page.locator('#claudeRuntimeChoices button[data-runtime="agy"]').isDisabled(), true, 'AGY is now current');
    assert.equal(await page.locator('#claudeRuntimeChoices button[data-runtime="claude"]').isDisabled(), false, 'Claude can now be selected');
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');
    assert.deepEqual(errors, []);
});

test('Pi badge offers Restart session, 3-stage model & effort picker, and Back navigation', async t => {
    const browser = await chromium.launch({ executablePath: '/usr/bin/google-chrome', args: ['--no-sandbox'] });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
    const errors = [], requests = [];
    page.on('pageerror', e => errors.push(e.message));
    const provider = {
        agent: 'pi',
        stage: 'provider',
        title: '⚙ Model Picker — Select Provider',
        cursor: 0,
        effort: 'medium',
        fingerprint: 'pi-prov',
        options: [
            { id: 'abliteration', label: 'Abliteration AI (1 model)', description: 'current' },
            { id: 'local-qwen', label: 'Local Qwen (RTX 4090 llama.cpp) (1 model)', description: '' },
            { id: 'openrouter', label: 'OpenRouter (2 models)', description: '' },
        ],
    };
    const model = {
        agent: 'pi',
        stage: 'model',
        title: '⚙ Model Picker — OpenRouter',
        cursor: 0,
        effort: 'medium',
        fingerprint: 'pi-model',
        options: [
            { id: 'openrouter/auto', label: 'openrouter/auto', description: 'Auto Router' },
            { id: 'z-ai/glm-5-turbo', label: 'z-ai/glm-5-turbo', description: 'GLM 5 Turbo' },
        ],
    };
    const effort = {
        agent: 'pi',
        stage: 'effort',
        title: '⚙ Model Picker — Reasoning effort for z-ai/glm-5-turbo',
        cursor: 1,
        effort: 'medium',
        fingerprint: 'pi-effort',
        options: [
            { id: 'low', label: 'low', description: '' },
            { id: 'medium', label: 'medium', description: 'current' },
            { id: 'high', label: 'high', description: '' },
        ],
    };
    let current = provider;
    await page.route('http://picker.test/**', async route => {
        const endpoint = new URL(route.request().url()).pathname;
        if (endpoint.startsWith('/fonts/')) return route.fulfill({ path: `static${endpoint}` });
        if (endpoint === '/') return route.fulfill({
            contentType: 'text/html',
            body: '<div class="session-bar" style="justify-content:flex-end"><button id="agentIndicator" class="agent-indicator" data-agent="pi">PI ▾</button><select id="sessionSelect"><option value="local::0::@7">pi-win</option></select></div>',
        });
        if (endpoint === '/api/hosts') return route.fulfill({ json: { default_host: 'local', hosts: [{ id: 'local' }] } });
        if (endpoint === '/api/agents') return route.fulfill({ json: { agents: ['agy', 'claude', 'pi'] } });
        if (endpoint === '/api/openrouter-rankings') return route.fulfill({ json: { available: false } });
        assert.equal(endpoint, '/api/session-model');
        const req = route.request().postDataJSON();
        requests.push(req);
        if (req.action === 'restart') {
            return route.fulfill({ json: { success: true, target: '%7', closed: true, restarted: true, agent: 'pi', session_id: '8b3a5f12-2d9e-4c11-9f00-123456789abc' } });
        }
        if (req.action === 'open') current = provider;
        else if (req.action === 'select') {
            if (current.stage === 'provider') current = model;
            else if (current.stage === 'model') current = effort;
            else current = { ...effort, cursor: req.index };
        } else if (req.action === 'back') {
            current = current.stage === 'effort' ? model : provider;
        } else if (req.action === 'apply') {
            return route.fulfill({ json: { success: true, target: '%7', closed: true, applied: true } });
        }
        return route.fulfill({ json: { success: true, target: '%7', catalog_complete: true, menu: current } });
    });
    await page.goto('http://picker.test/');
    await page.addStyleTag({ content: fs.readFileSync('static/app.css', 'utf8') });
    await page.addScriptTag({ content: 'const agentIndicator = document.getElementById("agentIndicator"), sessionSelect = document.getElementById("sessionSelect"); const allWindows = [{target: "local::0::@7", host: "local", window_id: "@7", nativeTarget: "0:7"}]; const notices = []; function showStatus(text, type) { notices.push({ text, type }); } function captureOutput() {}' });
    await page.addScriptTag({ path: 'static/hosts.js' });
    await page.addScriptTag({ path: 'static/session-model.js' });

    await page.locator('#agentIndicator').click();
    await page.locator('#claudeSessionMenu.show').waitFor();
    assert.equal(await page.locator('#claudeMenuRestart').isVisible(), true);
    assert.match(await page.locator('#claudeRestartSub').textContent(), /pi --session-id/);
    await page.locator('#claudeMenuRestart').click();
    await page.waitForFunction(() => notices.some(n => n.text === 'PI RESTARTED (8b3a5f12)'));
    assert.equal(await page.locator('#agentIndicator').textContent(), 'PI ▾');

    await page.locator('#agentIndicator').click();
    await page.locator('#claudeMenuModel').click();
    await page.getByRole('button', { name: /Local Qwen/ }).waitFor();
    const providerTexts = await page.locator('.sm-option').allTextContents();
    assert.match(providerTexts[0], /Abliteration AI/);
    assert.match(providerTexts[1], /Local Qwen/);
    await page.getByRole('button', { name: /OpenRouter/ }).click();
    assert.equal(requests.some(r => r.action === 'catalog'), false, 'Pi sends full catalog on select');
    await page.getByRole('button', { name: '← BACK' }).click();
    await page.getByRole('button', { name: /OpenRouter/ }).waitFor();
    await page.getByRole('button', { name: /OpenRouter/ }).click();
    await page.getByRole('button', { name: /z-ai\/glm-5-turbo/ }).click();
    await page.getByRole('button', { name: 'high', exact: true }).click();
    await page.getByRole('button', { name: 'APPLY', exact: true }).click();
    await page.locator('#sessionModelModal').waitFor({ state: 'hidden' });
    assert.equal(requests.at(-1).action, 'apply');
    assert.equal(requests.at(-1).model, 'z-ai/glm-5-turbo');
    assert.equal(requests.at(-1).effort, 'high');
    assert.deepEqual(errors, []);
});
