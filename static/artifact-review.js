/* ── AGY Artifact Review UI ─────────────────────────────────────────
   Docked bottom bar + mobile-first Markdown/line-comment review sheet.
   Reads conversation artifacts directly from ~/.gemini/antigravity-cli/brain
   via POST /api/agy/artifacts and submits reviews in AGY's exact native
   format via POST /api/agy/artifact-review. */
(() => {
    const DRAFT_STORAGE_KEY = 'tmux-agy-artifact-drafts-v1';
    const VIEWED_STORAGE_KEY = 'tmux-agy-artifact-viewed-v1';

    const artifactBar = document.getElementById('artifactBar');
    const artifactBarLabel = document.getElementById('artifactBarLabel');
    const artifactBarDraft = document.getElementById('artifactBarDraft');
    const artifactBarAction = document.getElementById('artifactBarAction');

    const artifactModal = document.getElementById('artifactModal');
    const artifactSheet = document.getElementById('artifactSheet');
    const artifactModalTitle = document.getElementById('artifactModalTitle');
    const artifactTocBtn = document.getElementById('artifactTocBtn');
    const artifactModeSwitch = document.getElementById('artifactModeSwitch');
    const artifactModeRead = document.getElementById('artifactModeRead');
    const artifactModeLines = document.getElementById('artifactModeLines');
    const artifactMoreBtn = document.getElementById('artifactMoreBtn');
    const artifactCloseBtn = document.getElementById('artifactCloseBtn');

    const artifactTocMenu = document.getElementById('artifactTocMenu');
    const artifactMoreMenu = document.getElementById('artifactMoreMenu');
    const artifactReloadItem = document.getElementById('artifactReloadItem');
    const artifactCopyPathItem = document.getElementById('artifactCopyPathItem');
    const artifactOpenTuiItem = document.getElementById('artifactOpenTuiItem');
    const artifactClearDraftItem = document.getElementById('artifactClearDraftItem');
    const artifactDismissBarItem = document.getElementById('artifactDismissBarItem');

    const artifactTabs = document.getElementById('artifactTabs');
    const artifactMeta = document.getElementById('artifactMeta');
    const artifactMetaSummary = document.getElementById('artifactMetaSummary');
    const artifactMetaSub = document.getElementById('artifactMetaSub');
    const artifactFileVerdict = document.getElementById('artifactFileVerdict');
    const artifactMarkApprove = document.getElementById('artifactMarkApprove');
    const artifactMarkReject = document.getElementById('artifactMarkReject');

    const artifactUpdateBanner = document.getElementById('artifactUpdateBanner');
    const artifactUpdateReloadBtn = document.getElementById('artifactUpdateReloadBtn');
    const artifactWarningBanner = document.getElementById('artifactWarningBanner');
    const artifactBody = document.getElementById('artifactBody');

    const artifactFooter = document.getElementById('artifactFooter');
    const artifactErrorRow = document.getElementById('artifactErrorRow');
    const artifactErrorText = document.getElementById('artifactErrorText');
    const artifactQueueConfirmBtn = document.getElementById('artifactQueueConfirmBtn');
    const artifactNoteInput = document.getElementById('artifactNoteInput');
    const artifactActions = document.getElementById('artifactActions');

    if (!artifactBar || !artifactModal) return;

    let currentTarget = '';
    let currentHint = null;
    const dismissedFingerprints = new Map(); // host::target -> fingerprint

    // Active modal session state (pinned to host + target on open)
    let modalHost = '';
    let modalTarget = '';
    let modalNativeTarget = '';
    let modalConvId = null;
    let modalArtifacts = [];
    let modalSelectedName = '';
    let modalViewMode = 'read'; // 'read' | 'lines'
    let modalLoadedFingerprint = null;
    let modalLoading = false;
    let modalSubmitting = false;
    let modalPaneBusy = false;
    let modalTuiOpen = false;
    let modalHeadings = [];
    let pendingPayload = null;
    let activeComposer = null; // { name, line, editId, initialText }
    let rejectArmedTimer = null;
    let rejectArmed = false;

    function loadJsonMap(key) {
        try {
            const raw = sessionStorage.getItem(key);
            const parsed = raw ? JSON.parse(raw) : {};
            return parsed && typeof parsed === 'object' ? parsed : {};
        } catch {
            return {};
        }
    }

    function saveJsonMap(key, map) {
        try {
            sessionStorage.setItem(key, JSON.stringify(map));
        } catch {
            // Ignore quota / privacy mode failures.
        }
    }

    let draftStore = loadJsonMap(DRAFT_STORAGE_KEY);
    let viewedStore = loadJsonMap(VIEWED_STORAGE_KEY);

    function targetInfo(target) {
        if (typeof windowInfo === 'function') return windowInfo(target);
        return { host: '', nativeTarget: target, window_id: null };
    }

    function draftKey(host, convId, target) {
        return `${host || 'local'}::${convId || target || '0'}`;
    }

    function getDraft(host, convId, target) {
        const key = draftKey(host, convId, target);
        const existing = draftStore[key];
        if (existing && typeof existing === 'object') {
            return {
                decisions: existing.decisions && typeof existing.decisions === 'object' ? { ...existing.decisions } : {},
                comments: Array.isArray(existing.comments) ? existing.comments.map(c => ({ ...c })) : [],
                note: typeof existing.note === 'string' ? existing.note : '',
            };
        }
        return { decisions: {}, comments: [], note: '' };
    }

    function setDraft(host, convId, target, draft) {
        const key = draftKey(host, convId, target);
        const hasDecisions = Object.keys(draft.decisions || {}).length > 0;
        const hasComments = (draft.comments || []).length > 0;
        const hasNote = !!(draft.note && draft.note.trim());
        if (!hasDecisions && !hasComments && !hasNote) {
            delete draftStore[key];
        } else {
            draftStore[key] = draft;
        }
        saveJsonMap(DRAFT_STORAGE_KEY, draftStore);
        renderBottomBar();
    }

    function clearDraftForCurrentModal() {
        setDraft(modalHost, modalConvId, modalTarget, { decisions: {}, comments: [], note: '' });
        if (currentHint?.conversation_id && currentHint.conversation_id !== modalConvId) {
            setDraft(modalHost, currentHint.conversation_id, modalTarget, { decisions: {}, comments: [], note: '' });
        }
        artifactNoteInput.value = '';
        autoSizeNote();
        activeComposer = null;
        disarmReject();
    }

    function activeDraft() {
        return getDraft(modalHost, modalConvId, modalTarget);
    }

    function updateActiveDraft(mutator) {
        const draft = activeDraft();
        mutator(draft);
        setDraft(modalHost, modalConvId, modalTarget, draft);
    }

    function draftSummaryCounts(draft) {
        const comments = (draft.comments || []).length;
        const decisions = Object.keys(draft.decisions || {}).length;
        const hasNote = !!(draft.note && draft.note.trim());
        return { comments, decisions, hasNote, total: comments + decisions + (hasNote ? 1 : 0) };
    }

    function escapeHtmlLocal(text) {
        return String(text ?? '')
            .replace(/&/g, '&amp;')
            .replace(/</g, '&lt;')
            .replace(/>/g, '&gt;')
            .replace(/"/g, '&quot;');
    }

    function formatRelativeTime(iso) {
        if (!iso) return '';
        const ms = Date.parse(iso);
        if (Number.isNaN(ms)) return '';
        const diffSec = Math.max(0, Math.round((Date.now() - ms) / 1000));
        if (diffSec < 45) return 'just now';
        const diffMin = Math.round(diffSec / 60);
        if (diffMin < 60) return `${diffMin}m ago`;
        const diffHr = Math.round(diffMin / 60);
        if (diffHr < 24) return `${diffHr}h ago`;
        const diffDay = Math.round(diffHr / 24);
        return `${diffDay}d ago`;
    }

    function formatBytes(n) {
        if (!Number.isFinite(n) || n < 0) return '';
        if (n < 1024) return `${n} B`;
        if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
        return `${(n / (1024 * 1024)).toFixed(1)} MB`;
    }

    function renderBottomBar() {
        if (!currentTarget || !currentHint) {
            artifactBar.hidden = true;
            artifactBar.classList.remove('show');
            return;
        }
        const info = targetInfo(currentTarget);
        const dismissKey = `${info.host}::${currentTarget}`;
        if (dismissedFingerprints.get(dismissKey) === currentHint.fingerprint) {
            artifactBar.hidden = true;
            artifactBar.classList.remove('show');
            return;
        }

        const count = currentHint.count || 1;
        const countWord = count === 1 ? '1 ARTIFACT' : `${count} ARTIFACTS`;
        let label = countWord;
        if (currentHint.primary_name) {
            label = count > 1
                ? `${countWord} · ${currentHint.primary_name} +${count - 1}`
                : `${countWord} · ${currentHint.primary_name}`;
        }

        const draft = getDraft(info.host, currentHint.conversation_id, currentTarget);
        const counts = draftSummaryCounts(draft);
        const viewedFp = viewedStore[dismissKey];
        const isUpdated = !!(viewedFp && viewedFp !== currentHint.fingerprint);

        if (counts.comments > 0) {
            artifactBarDraft.hidden = false;
            artifactBarDraft.textContent = counts.comments === 1 ? '1 COMMENT' : `${counts.comments} COMMENTS`;
            artifactBarAction.textContent = 'RESUME';
        } else if (counts.total > 0) {
            artifactBarDraft.hidden = false;
            artifactBarDraft.textContent = 'DRAFT';
            artifactBarAction.textContent = 'RESUME';
        } else if (isUpdated) {
            artifactBarDraft.hidden = false;
            artifactBarDraft.textContent = 'UPDATED';
            artifactBarAction.textContent = 'REVIEW';
        } else {
            artifactBarDraft.hidden = true;
            artifactBarAction.textContent = 'REVIEW';
        }

        if (artifactBarLabel.textContent !== label) artifactBarLabel.textContent = label;
        const a11y = `Review ${label}`;
        artifactBar.title = a11y;
        artifactBar.setAttribute('aria-label', a11y);
        artifactBar.hidden = false;
        artifactBar.classList.add('show');
    }

    function updateAgyArtifacts(target, hint) {
        currentTarget = target || '';
        currentHint = hint || null;
        renderBottomBar();

        if (isOpen() && currentTarget === modalTarget && currentHint) {
            if (modalLoadedFingerprint && currentHint.fingerprint !== modalLoadedFingerprint) {
                artifactUpdateBanner.hidden = false;
            }
        }
    }

    function isOpen() {
        return artifactModal.classList.contains('show');
    }

    function setError(message, showQueueBtn = false) {
        if (!message) {
            artifactErrorRow.hidden = true;
            artifactErrorText.textContent = '';
            artifactQueueConfirmBtn.hidden = true;
            pendingPayload = null;
            return;
        }
        artifactErrorText.textContent = message;
        artifactQueueConfirmBtn.hidden = !showQueueBtn;
        artifactErrorRow.hidden = false;
    }

    function disarmReject() {
        rejectArmed = false;
        if (rejectArmedTimer) {
            clearTimeout(rejectArmedTimer);
            rejectArmedTimer = null;
        }
    }

    function autoSizeNote() {
        artifactNoteInput.style.height = 'auto';
        const maxH = 96;
        artifactNoteInput.style.height = `${Math.min(artifactNoteInput.scrollHeight, maxH)}px`;
    }

    function closeMenus() {
        artifactTocMenu.hidden = true;
        artifactTocBtn.setAttribute('aria-expanded', 'false');
        artifactMoreMenu.hidden = true;
        artifactMoreBtn.setAttribute('aria-expanded', 'false');
    }

    function closeModal() {
        closeMenus();
        disarmReject();
        activeComposer = null;
        pendingPayload = null;
        artifactModal.classList.remove('show');
        artifactUpdateBanner.hidden = true;
        setError('');
        renderBottomBar();
        if (typeof focusCommandInput === 'function') focusCommandInput();
    }

    function selectedArtifact() {
        return modalArtifacts.find(a => a.name === modalSelectedName) || modalArtifacts[0] || null;
    }

    function resolveImageSrc(rawSrc, artifact) {
        if (/^https?:\/\//i.test(rawSrc)) return rawSrc;
        let resolved = rawSrc;
        if (rawSrc.startsWith('file://')) {
            resolved = rawSrc.slice('file://'.length);
        } else if (!rawSrc.startsWith('/') && !rawSrc.startsWith('~/') && artifact?.path) {
            const slash = artifact.path.lastIndexOf('/');
            if (slash > 0) resolved = artifact.path.slice(0, slash + 1) + rawSrc;
        }
        return `/api/serve-image?host=${encodeURIComponent(modalHost)}&path=${encodeURIComponent(resolved)}`;
    }

    function renderInlineMarkdown(raw, artifact) {
        // Protect inline code spans first so markdown punctuation inside code is untouched.
        const tokens = [];
        let s = String(raw || '').replace(/`([^`\n]+)`/g, (_, code) => {
            const idx = tokens.length;
            tokens.push(`<code class="art-inline-code">${escapeHtmlLocal(code)}</code>`);
            return `\u0000CODE${idx}\u0000`;
        });
        s = escapeHtmlLocal(s);

        // Inline images: ![alt](src)
        s = s.replace(/!\[([^\]]*)\]\(([^)\s]+)\)/g, (_, alt, src) => {
            const url = resolveImageSrc(src.replace(/&amp;/g, '&'), artifact);
            return `<img class="art-md-img" src="${escapeHtmlLocal(url)}" alt="${alt}" loading="lazy">`;
        });

        // Links: [label](url)
        s = s.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (_, label, href) => {
            const cleanHref = href.replace(/&amp;/g, '&');
            if (/^https?:\/\//i.test(cleanHref)) {
                return `<a class="art-md-link" href="${escapeHtmlLocal(cleanHref)}" target="_blank" rel="noopener noreferrer">${label}</a>`;
            }
            if (cleanHref.startsWith('file://')) {
                const filePath = cleanHref.slice('file://'.length).split('#')[0];
                return `<a class="art-md-link art-file-link" href="#" data-file-path="${escapeHtmlLocal(filePath)}">${label}</a>`;
            }
            return label;
        });

        // Bold, italic, strikethrough
        s = s.replace(/\*\*([^*\n]+)\*\*/g, '<strong>$1</strong>');
        s = s.replace(/__([^_\n]+)__/g, '<strong>$1</strong>');
        s = s.replace(/~~([^~\n]+)~~/g, '<del>$1</del>');
        s = s.replace(/(^|[\s(])\*([^*\n]+)\*(?=[\s).,;:!?]|$)/g, '$1<em>$2</em>');

        // Restore inline code tokens
        s = s.replace(/\u0000CODE(\d+)\u0000/g, (_, i) => tokens[Number(i)] || '');
        return s;
    }

    function isTableSeparator(line) {
        const trimmed = line.trim();
        if (!trimmed.includes('|')) return false;
        const cells = trimmed.replace(/^\|/, '').replace(/\|$/, '').split('|');
        return cells.length >= 2 && cells.every(c => /^\s*:?-{3,}:?\s*$/.test(c));
    }

    function splitTableRow(line) {
        return line.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map(c => c.trim());
    }

    function parseMarkdownBlocks(text) {
        const lines = String(text || '').replace(/\r\n/g, '\n').split('\n');
        const blocks = [];
        const headings = [];
        let i = 0;

        while (i < lines.length) {
            const line = lines[i];
            const trimmed = line.trim();
            if (!trimmed) {
                i++;
                continue;
            }

            // Fenced code block
            const fence = trimmed.match(/^(`{3,}|~{3,})(.*)$/);
            if (fence) {
                const marker = fence[1];
                const lang = fence[2].trim();
                const startLine = i + 1;
                i++;
                const codeLines = [];
                while (i < lines.length && !lines[i].trim().startsWith(marker)) {
                    codeLines.push(lines[i]);
                    i++;
                }
                if (i < lines.length) i++;
                blocks.push({ type: 'code', lang, code: codeLines.join('\n'), startLine, endLine: i });
                continue;
            }

            // Heading
            const hMatch = line.match(/^(#{1,4})\s+(.+?)\s*#*$/);
            if (hMatch) {
                const level = hMatch[1].length;
                const title = hMatch[2].trim();
                const id = `art-sec-${headings.length}`;
                headings.push({ id, level, title, line: i + 1 });
                blocks.push({ type: 'heading', level, title, id, startLine: i + 1, endLine: i + 1 });
                i++;
                continue;
            }

            // Horizontal rule
            if (/^(\*{3,}|-{3,}|_{3,})$/.test(trimmed)) {
                blocks.push({ type: 'hr', startLine: i + 1, endLine: i + 1 });
                i++;
                continue;
            }

            // Table
            if (line.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
                const startLine = i + 1;
                const headers = splitTableRow(line);
                i += 2;
                const rows = [];
                while (i < lines.length && lines[i].trim() && lines[i].includes('|')) {
                    rows.push(splitTableRow(lines[i]));
                    i++;
                }
                blocks.push({ type: 'table', headers, rows, startLine, endLine: i });
                continue;
            }

            // Blockquote / GitHub Alert
            if (trimmed.startsWith('>')) {
                const startLine = i + 1;
                const qLines = [];
                while (i < lines.length && lines[i].trim().startsWith('>')) {
                    qLines.push(lines[i].trim().replace(/^>\s?/, ''));
                    i++;
                }
                let alertKind = null;
                if (qLines.length > 0) {
                    const am = qLines[0].match(/^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]\s*(.*)$/i);
                    if (am) {
                        alertKind = am[1].toLowerCase();
                        qLines[0] = am[2];
                        if (!qLines[0]) qLines.shift();
                    }
                }
                blocks.push({ type: 'quote', alertKind, lines: qLines, startLine, endLine: i });
                continue;
            }

            // Lists (unordered / ordered / task)
            const ulMatch = line.match(/^(\s*)[-*+]\s+(.*)$/);
            const olMatch = line.match(/^(\s*)\d+\.\s+(.*)$/);
            if (ulMatch || olMatch) {
                const ordered = !!olMatch;
                const startLine = i + 1;
                const items = [];
                while (i < lines.length) {
                    const cur = lines[i];
                    const m = ordered
                        ? cur.match(/^(\s*)\d+\.\s+(.*)$/)
                        : cur.match(/^(\s*)[-*+]\s+(.*)$/);
                    if (m) {
                        let content = m[2];
                        let checked = null;
                        const tm = content.match(/^\[([ xX])\]\s+(.*)$/);
                        if (tm) {
                            checked = tm[1].toLowerCase() === 'x';
                            content = tm[2];
                        }
                        items.push({ line: i + 1, indent: Math.min(2, Math.floor(m[1].length / 2)), checked, text: content });
                        i++;
                    } else if (cur.trim() && /^\s{2,}/.test(cur) && items.length > 0) {
                        items[items.length - 1].text += ' ' + cur.trim();
                        i++;
                    } else {
                        break;
                    }
                }
                blocks.push({ type: 'list', ordered, items, startLine, endLine: i });
                continue;
            }

            // Paragraph
            const startLine = i + 1;
            const pLines = [];
            while (i < lines.length) {
                const cur = lines[i];
                const t = cur.trim();
                if (!t) break;
                if (
                    /^(`{3,}|~{3,})/.test(t) ||
                    /^#{1,4}\s+/.test(cur) ||
                    /^(\*{3,}|-{3,}|_{3,})$/.test(t) ||
                    t.startsWith('>') ||
                    /^\s*[-*+]\s+/.test(cur) ||
                    /^\s*\d+\.\s+/.test(cur) ||
                    (cur.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1]))
                ) {
                    break;
                }
                pLines.push(t);
                i++;
            }
            blocks.push({ type: 'para', text: pLines.join(' '), startLine, endLine: i });
        }

        return { blocks, headings };
    }

    function createCommentCard(comment) {
        const card = document.createElement('div');
        card.className = 'art-comment-card';
        const meta = document.createElement('div');
        meta.className = 'art-comment-head';
        const tag = document.createElement('span');
        tag.className = 'art-comment-tag';
        tag.textContent = comment.line ? `💬 L${comment.line}` : '💬 FILE COMMENT';
        const btns = document.createElement('span');
        btns.className = 'art-comment-btns';

        const editBtn = document.createElement('button');
        editBtn.type = 'button';
        editBtn.className = 'art-comment-btn';
        editBtn.textContent = 'Edit';
        editBtn.addEventListener('click', (e) => {
            e.stopPropagation();
            openInlineComposer(comment.name, comment.line, comment.id, comment.text);
        });

        const delBtn = document.createElement('button');
        delBtn.type = 'button';
        delBtn.className = 'art-comment-btn art-comment-del';
        delBtn.textContent = 'Delete';
        delBtn.addEventListener('click', (e) => {
            e.stopPropagation();
            updateActiveDraft(d => {
                d.comments = d.comments.filter(c => c.id !== comment.id);
            });
            renderAllModalSections();
        });

        btns.append(editBtn, delBtn);
        meta.append(tag, btns);

        const body = document.createElement('div');
        body.className = 'art-comment-text';
        body.textContent = comment.text;

        card.append(meta, body);
        return card;
    }

    function createInlineComposer(name, line, editId, initialText) {
        const box = document.createElement('div');
        box.className = 'art-composer';
        box.addEventListener('click', e => e.stopPropagation());

        const label = document.createElement('div');
        label.className = 'art-composer-label';
        label.textContent = line ? `Comment on ${name} · L${line}` : `Comment on ${name}`;

        const input = document.createElement('textarea');
        input.className = 'art-composer-input';
        input.rows = 2;
        input.placeholder = 'Write feedback for AGY…';
        input.value = initialText || '';

        const actions = document.createElement('div');
        actions.className = 'art-composer-actions';

        const cancelBtn = document.createElement('button');
        cancelBtn.type = 'button';
        cancelBtn.className = 'art-tool-btn';
        cancelBtn.textContent = 'CANCEL';
        cancelBtn.addEventListener('click', () => {
            activeComposer = null;
            renderArtifactContent();
        });

        const save = () => {
            const text = input.value.trim();
            if (!text) {
                activeComposer = null;
                renderArtifactContent();
                return;
            }
            updateActiveDraft(d => {
                if (editId) {
                    const target = d.comments.find(c => c.id === editId);
                    if (target) target.text = text;
                } else {
                    d.comments.push({
                        id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
                        name,
                        line: line || null,
                        text,
                    });
                }
            });
            activeComposer = null;
            renderAllModalSections();
        };

        const saveBtn = document.createElement('button');
        saveBtn.type = 'button';
        saveBtn.className = 'art-btn art-btn-primary art-btn-sm';
        saveBtn.textContent = editId ? 'UPDATE' : 'SAVE COMMENT';
        saveBtn.addEventListener('click', save);

        input.addEventListener('keydown', (e) => {
            e.stopPropagation();
            if (e.key === 'Escape') {
                e.preventDefault();
                activeComposer = null;
                renderArtifactContent();
            } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
                e.preventDefault();
                save();
            }
        });

        actions.append(cancelBtn, saveBtn);
        box.append(label, input, actions);
        setTimeout(() => {
            input.focus();
            input.setSelectionRange(input.value.length, input.value.length);
            box.scrollIntoView({ block: 'nearest' });
        }, 20);
        return box;
    }

    function openInlineComposer(name, line, editId = null, initialText = '') {
        closeMenus();
        activeComposer = { name, line: line || null, editId, initialText };
        renderArtifactContent();
    }

    function renderReadMode(artifact, commentsForFile) {
        const { blocks, headings } = parseMarkdownBlocks(artifact.content || '');
        modalHeadings = headings;
        renderTocMenu();

        const container = document.createElement('div');
        container.className = 'art-md';

        const renderedCommentIds = new Set();

        for (const block of blocks) {
            const wrap = document.createElement('div');
            wrap.className = `art-block art-block-${block.type}`;
            wrap.dataset.startLine = String(block.startLine);
            wrap.dataset.endLine = String(block.endLine);

            const row = document.createElement('div');
            row.className = 'art-block-row';

            const content = document.createElement('div');
            content.className = 'art-block-content';

            if (block.type === 'heading') {
                const h = document.createElement(`h${block.level}`);
                h.id = block.id;
                h.innerHTML = renderInlineMarkdown(block.title, artifact);
                content.append(h);
            } else if (block.type === 'para') {
                const p = document.createElement('p');
                p.innerHTML = renderInlineMarkdown(block.text, artifact);
                content.append(p);
            } else if (block.type === 'hr') {
                content.append(document.createElement('hr'));
            } else if (block.type === 'code') {
                const codeBox = document.createElement('div');
                codeBox.className = 'art-code-wrap';
                const top = document.createElement('div');
                top.className = 'art-code-bar';
                const langEl = document.createElement('span');
                langEl.textContent = block.lang || 'code';
                const copyBtn = document.createElement('button');
                copyBtn.type = 'button';
                copyBtn.className = 'art-code-copy';
                copyBtn.textContent = 'COPY';
                copyBtn.addEventListener('click', (e) => {
                    e.stopPropagation();
                    navigator.clipboard?.writeText(block.code).then(() => {
                        copyBtn.textContent = 'COPIED';
                        setTimeout(() => { copyBtn.textContent = 'COPY'; }, 1200);
                    }).catch(() => {});
                });
                top.append(langEl, copyBtn);
                const pre = document.createElement('pre');
                const code = document.createElement('code');
                code.textContent = block.code;
                pre.append(code);
                codeBox.append(top, pre);
                content.append(codeBox);
            } else if (block.type === 'table') {
                const tableWrap = document.createElement('div');
                tableWrap.className = 'art-table-wrap';
                const table = document.createElement('table');
                const thead = document.createElement('thead');
                const htr = document.createElement('tr');
                for (const cell of block.headers) {
                    const th = document.createElement('th');
                    th.innerHTML = renderInlineMarkdown(cell, artifact);
                    htr.append(th);
                }
                thead.append(htr);
                const tbody = document.createElement('tbody');
                for (const r of block.rows) {
                    const tr = document.createElement('tr');
                    for (let c = 0; c < block.headers.length; c++) {
                        const td = document.createElement('td');
                        td.innerHTML = renderInlineMarkdown(r[c] || '', artifact);
                        tr.append(td);
                    }
                    tbody.append(tr);
                }
                table.append(thead, tbody);
                tableWrap.append(table);
                content.append(tableWrap);
            } else if (block.type === 'quote') {
                const bq = document.createElement('blockquote');
                if (block.alertKind) {
                    bq.className = `art-alert art-alert-${block.alertKind}`;
                    const badge = document.createElement('div');
                    badge.className = 'art-alert-title';
                    badge.textContent = block.alertKind.toUpperCase();
                    bq.append(badge);
                }
                const p = document.createElement('p');
                p.innerHTML = block.lines.map(l => renderInlineMarkdown(l, artifact)).join('<br>');
                bq.append(p);
                content.append(bq);
            } else if (block.type === 'list') {
                const listEl = document.createElement(block.ordered ? 'ol' : 'ul');
                for (const item of block.items) {
                    const li = document.createElement('li');
                    if (item.indent > 0) li.style.marginLeft = `${item.indent * 1.1}rem`;
                    if (item.checked !== null) {
                        li.className = 'art-task-item';
                        const cb = document.createElement('span');
                        cb.className = `art-task-box${item.checked ? ' checked' : ''}`;
                        cb.textContent = item.checked ? '✓' : '';
                        const txt = document.createElement('span');
                        txt.innerHTML = renderInlineMarkdown(item.text, artifact);
                        li.append(cb, txt);
                    } else {
                        li.innerHTML = renderInlineMarkdown(item.text, artifact);
                    }
                    listEl.append(li);
                }
                content.append(listEl);
            }

            row.append(content);

            if (block.type !== 'hr') {
                const addBtn = document.createElement('button');
                addBtn.type = 'button';
                addBtn.className = 'art-block-comment-btn';
                addBtn.title = `Comment on L${block.startLine}`;
                addBtn.setAttribute('aria-label', `Add comment on line ${block.startLine}`);
                addBtn.textContent = `+L${block.startLine}`;
                addBtn.addEventListener('click', () => {
                    openInlineComposer(artifact.name, block.startLine);
                });
                row.append(addBtn);
            }

            wrap.append(row);

            // Render saved comments anchored within this block's line range.
            const blockComments = commentsForFile.filter(
                c => c.line && c.line >= block.startLine && c.line <= block.endLine
            );
            for (const c of blockComments) {
                renderedCommentIds.add(c.id);
                wrap.append(createCommentCard(c));
            }

            // Render active composer if anchored inside this block.
            if (
                activeComposer &&
                activeComposer.name === artifact.name &&
                activeComposer.line &&
                activeComposer.line >= block.startLine &&
                activeComposer.line <= block.endLine
            ) {
                wrap.append(
                    createInlineComposer(
                        activeComposer.name,
                        activeComposer.line,
                        activeComposer.editId,
                        activeComposer.initialText
                    )
                );
            }

            container.append(wrap);
        }

        // Any file-level or out-of-range comments appear cleanly at the bottom.
        const remaining = commentsForFile.filter(c => !renderedCommentIds.has(c.id));
        for (const c of remaining) {
            container.append(createCommentCard(c));
        }

        // Wire clickable file:// links inside rendered Markdown to #fileModal.
        container.addEventListener('click', (e) => {
            const link = e.target.closest('a.art-file-link');
            if (link && typeof openFileModal === 'function') {
                e.preventDefault();
                openFileModal(link.dataset.filePath, modalHost);
            }
        });

        return container;
    }

    function renderLinesMode(artifact, commentsForFile) {
        modalHeadings = [];
        renderTocMenu();

        const raw = String(artifact.content || '').replace(/\r\n/g, '\n');
        const lines = raw.split('\n');
        const container = document.createElement('div');
        container.className = 'art-lines';

        const hint = document.createElement('div');
        hint.className = 'art-lines-hint';
        hint.textContent = 'Tap any line to attach an inline comment (L#)';
        container.append(hint);

        const byLine = new Map();
        const fileComments = [];
        for (const c of commentsForFile) {
            if (c.line) {
                if (!byLine.has(c.line)) byLine.set(c.line, []);
                byLine.get(c.line).push(c);
            } else {
                fileComments.push(c);
            }
        }

        lines.forEach((lineText, idx) => {
            const lineNum = idx + 1;
            const lineComments = byLine.get(lineNum) || [];

            const row = document.createElement('button');
            row.type = 'button';
            row.className = 'art-line-row' + (lineComments.length ? ' has-comment' : '');
            row.dataset.line = String(lineNum);

            const gutter = document.createElement('span');
            gutter.className = 'art-line-num';
            gutter.textContent = lineComments.length ? `${lineNum} 💬` : String(lineNum);

            const code = document.createElement('span');
            code.className = 'art-line-text';
            code.textContent = lineText || ' ';

            row.append(gutter, code);
            row.addEventListener('click', () => {
                openInlineComposer(artifact.name, lineNum);
            });
            container.append(row);

            for (const c of lineComments) {
                container.append(createCommentCard(c));
            }
            if (activeComposer && activeComposer.name === artifact.name && activeComposer.line === lineNum) {
                container.append(
                    createInlineComposer(
                        activeComposer.name,
                        lineNum,
                        activeComposer.editId,
                        activeComposer.initialText
                    )
                );
            }
        });

        for (const c of fileComments) {
            container.append(createCommentCard(c));
        }

        return container;
    }

    function renderImageMode(artifact, commentsForFile) {
        modalHeadings = [];
        renderTocMenu();

        const container = document.createElement('div');
        container.className = 'art-media';

        const imgWrap = document.createElement('div');
        imgWrap.className = 'art-media-frame';
        const img = document.createElement('img');
        img.src = `/api/serve-image?host=${encodeURIComponent(modalHost)}&path=${encodeURIComponent(artifact.path)}`;
        img.alt = artifact.name;
        imgWrap.append(img);
        container.append(imgWrap);

        const addBtn = document.createElement('button');
        addBtn.type = 'button';
        addBtn.className = 'art-tool-btn art-media-comment-btn';
        addBtn.textContent = '+ COMMENT ON THIS IMAGE';
        addBtn.addEventListener('click', () => openInlineComposer(artifact.name, null));
        container.append(addBtn);

        for (const c of commentsForFile) {
            container.append(createCommentCard(c));
        }
        if (activeComposer && activeComposer.name === artifact.name) {
            container.append(
                createInlineComposer(
                    activeComposer.name,
                    null,
                    activeComposer.editId,
                    activeComposer.initialText
                )
            );
        }
        return container;
    }

    function renderTocMenu() {
        const showToc = modalViewMode === 'read' && modalHeadings.length >= 2;
        artifactTocBtn.hidden = !showToc;
        if (!showToc) {
            artifactTocMenu.hidden = true;
            artifactTocBtn.setAttribute('aria-expanded', 'false');
            return;
        }
        artifactTocMenu.replaceChildren();
        for (const h of modalHeadings) {
            const btn = document.createElement('button');
            btn.type = 'button';
            btn.className = `art-toc-item art-toc-lvl-${h.level}`;
            btn.textContent = h.title;
            btn.addEventListener('click', () => {
                closeMenus();
                const el = document.getElementById(h.id);
                if (el) el.scrollIntoView({ behavior: 'smooth', block: 'start' });
            });
            artifactTocMenu.append(btn);
        }
    }

    function renderTabs() {
        if (modalArtifacts.length <= 1) {
            artifactTabs.hidden = true;
            return;
        }
        artifactTabs.hidden = false;
        artifactTabs.replaceChildren();
        const draft = activeDraft();
        for (const art of modalArtifacts) {
            const btn = document.createElement('button');
            btn.type = 'button';
            btn.role = 'tab';
            const selected = art.name === modalSelectedName;
            btn.className = 'art-tab' + (selected ? ' active' : '');
            btn.setAttribute('aria-selected', String(selected));

            const decision = draft.decisions[art.name];
            const commentCount = draft.comments.filter(c => c.name === art.name).length;

            let prefix = art.kind === 'image' ? '▣ ' : '';
            if (decision === 'approved') prefix = '✓ ';
            else if (decision === 'rejected') prefix = '✗ ';

            const nameSpan = document.createElement('span');
            nameSpan.textContent = `${prefix}${art.name}`;
            btn.append(nameSpan);

            if (commentCount > 0) {
                const badge = document.createElement('span');
                badge.className = 'art-tab-badge';
                badge.textContent = `💬${commentCount}`;
                btn.append(badge);
            }
            if (decision) btn.dataset.verdict = decision;

            btn.addEventListener('click', () => {
                if (modalSelectedName === art.name) return;
                modalSelectedName = art.name;
                activeComposer = null;
                closeMenus();
                renderAllModalSections();
                artifactBody.scrollTop = 0;
            });
            artifactTabs.append(btn);
        }
    }

    function renderMetaBar() {
        const art = selectedArtifact();
        if (!art) {
            artifactMeta.hidden = true;
            return;
        }
        artifactMeta.hidden = false;
        artifactModalTitle.textContent = modalArtifacts.length === 1
            ? art.name
            : `ARTIFACTS (${modalArtifacts.length})`;

        artifactMetaSummary.textContent = art.summary || art.path;
        const parts = [];
        if (art.updated_at) parts.push(`Updated ${formatRelativeTime(art.updated_at)}`);
        if (art.size_bytes) parts.push(formatBytes(art.size_bytes));
        if (art.request_feedback) parts.push('Review requested');
        if (art.truncated) parts.push('Preview truncated at 512 KB');
        artifactMetaSub.textContent = parts.join(' · ');

        // Mode switch only relevant for markdown artifacts; text artifacts default to lines.
        const isMarkdown = art.kind === 'markdown';
        artifactModeSwitch.hidden = !isMarkdown;
        artifactModeRead.classList.toggle('active', modalViewMode === 'read');
        artifactModeRead.setAttribute('aria-pressed', String(modalViewMode === 'read'));
        artifactModeLines.classList.toggle('active', modalViewMode === 'lines');
        artifactModeLines.setAttribute('aria-pressed', String(modalViewMode === 'lines'));

        // Per-file Approve / Reject pills shown when reviewing 2+ artifacts.
        if (modalArtifacts.length > 1) {
            artifactFileVerdict.hidden = false;
            const v = activeDraft().decisions[art.name] || '';
            artifactMarkApprove.classList.toggle('active', v === 'approved');
            artifactMarkApprove.setAttribute('aria-pressed', String(v === 'approved'));
            artifactMarkReject.classList.toggle('active', v === 'rejected');
            artifactMarkReject.setAttribute('aria-pressed', String(v === 'rejected'));
        } else {
            artifactFileVerdict.hidden = true;
        }
    }

    function renderWarnings() {
        if (modalTuiOpen) {
            artifactWarningBanner.textContent = "AGY's terminal /artifact panel is open — press Esc in the terminal before submitting.";
            artifactWarningBanner.hidden = false;
        } else if (modalPaneBusy) {
            artifactWarningBanner.textContent = 'AGY is currently working. You can read & comment now; submitting will ask to queue.';
            artifactWarningBanner.hidden = false;
        } else {
            artifactWarningBanner.hidden = true;
        }
    }

    function renderArtifactContent() {
        const scrollTop = artifactBody.scrollTop;
        artifactBody.replaceChildren();

        if (modalLoading) {
            const el = document.createElement('div');
            el.className = 'artifact-loading';
            el.textContent = 'Loading artifacts…';
            artifactBody.append(el);
            return;
        }

        const art = selectedArtifact();
        if (!art) {
            modalHeadings = [];
            renderTocMenu();
            const empty = document.createElement('div');
            empty.className = 'artifact-empty';
            const p = document.createElement('p');
            p.textContent = modalConvId
                ? 'No reviewable files were found in this conversation’s artifact folder.'
                : 'Could not locate an active AGY artifact directory for this pane.';
            const btn = document.createElement('button');
            btn.type = 'button';
            btn.className = 'art-btn art-btn-primary';
            btn.textContent = 'OPEN TUI /artifact (^R)';
            btn.addEventListener('click', openNativeTuiArtifact);
            empty.append(p, btn);
            artifactBody.append(empty);
            return;
        }

        const commentsForFile = activeDraft().comments.filter(c => c.name === art.name);

        if (art.kind === 'image') {
            artifactBody.append(renderImageMode(art, commentsForFile));
        } else if (art.kind === 'markdown' && modalViewMode === 'read') {
            artifactBody.append(renderReadMode(art, commentsForFile));
        } else {
            artifactBody.append(renderLinesMode(art, commentsForFile));
        }

        artifactBody.scrollTop = scrollTop;
    }

    function renderFooterActions() {
        artifactActions.replaceChildren();
        const draft = activeDraft();
        const counts = draftSummaryCounts(draft);
        const art = selectedArtifact();

        if (!art) {
            artifactFooter.hidden = true;
            return;
        }
        artifactFooter.hidden = false;

        if (modalArtifacts.length === 1) {
            const hasFeedback = counts.comments > 0 || counts.hasNote;
            if (!hasFeedback) {
                const rejectBtn = document.createElement('button');
                rejectBtn.type = 'button';
                rejectBtn.className = 'art-btn art-btn-danger' + (rejectArmed ? ' armed' : '');
                rejectBtn.disabled = modalSubmitting;
                rejectBtn.textContent = rejectArmed ? 'CONFIRM REJECT' : 'REJECT';
                rejectBtn.addEventListener('click', () => {
                    if (!rejectArmed) {
                        rejectArmed = true;
                        rejectArmedTimer = setTimeout(() => {
                            disarmReject();
                            renderFooterActions();
                        }, 2500);
                        renderFooterActions();
                        return;
                    }
                    disarmReject();
                    submitReviewPayload({
                        decisions: [{ name: art.name, verdict: 'rejected' }],
                        comments: [],
                        note: '',
                    });
                });

                const approveBtn = document.createElement('button');
                approveBtn.type = 'button';
                approveBtn.className = 'art-btn art-btn-approve';
                approveBtn.disabled = modalSubmitting;
                approveBtn.textContent = modalSubmitting ? 'SENDING…' : '✓ APPROVE';
                approveBtn.addEventListener('click', () => {
                    disarmReject();
                    submitReviewPayload({
                        decisions: [{ name: art.name, verdict: 'approved' }],
                        comments: [],
                        note: '',
                    });
                });
                artifactActions.append(rejectBtn, approveBtn);
            } else {
                const approveNotesBtn = document.createElement('button');
                approveNotesBtn.type = 'button';
                approveNotesBtn.className = 'art-btn art-btn-secondary';
                approveNotesBtn.disabled = modalSubmitting;
                approveNotesBtn.textContent = '✓ APPROVE + NOTES';
                approveNotesBtn.addEventListener('click', () => {
                    submitReviewPayload({
                        decisions: [{ name: art.name, verdict: 'approved' }],
                        comments: draft.comments,
                        note: draft.note,
                    });
                });

                const sendBtn = document.createElement('button');
                sendBtn.type = 'button';
                sendBtn.className = 'art-btn art-btn-primary';
                sendBtn.disabled = modalSubmitting;
                const badge = counts.comments > 0 ? ` (${counts.comments})` : '';
                sendBtn.textContent = modalSubmitting ? 'SENDING…' : `SEND FEEDBACK${badge}`;
                sendBtn.addEventListener('click', () => {
                    submitReviewPayload({
                        decisions: [],
                        comments: draft.comments,
                        note: draft.note,
                    });
                });
                artifactActions.append(approveNotesBtn, sendBtn);
            }
            return;
        }

        // Multi-artifact footer
        const markedCount = counts.decisions;
        const hasAny = counts.total > 0;
        if (!hasAny) {
            const approveAllBtn = document.createElement('button');
            approveAllBtn.type = 'button';
            approveAllBtn.className = 'art-btn art-btn-approve';
            approveAllBtn.disabled = modalSubmitting;
            approveAllBtn.textContent = modalSubmitting
                ? 'SENDING…'
                : `✓ APPROVE ALL (${modalArtifacts.length})`;
            approveAllBtn.addEventListener('click', () => {
                submitReviewPayload({
                    decisions: modalArtifacts.map(a => ({ name: a.name, verdict: 'approved' })),
                    comments: [],
                    note: '',
                });
            });
            artifactActions.append(approveAllBtn);
        } else {
            const summaryBits = [];
            if (markedCount > 0) summaryBits.push(`${markedCount} marked`);
            if (counts.comments > 0) summaryBits.push(`${counts.comments} comment${counts.comments === 1 ? '' : 's'}`);
            const submitBtn = document.createElement('button');
            submitBtn.type = 'button';
            submitBtn.className = 'art-btn art-btn-primary';
            submitBtn.disabled = modalSubmitting;
            submitBtn.textContent = modalSubmitting
                ? 'SENDING…'
                : `SUBMIT REVIEW${summaryBits.length ? ` (${summaryBits.join(', ')})` : ''}`;
            submitBtn.addEventListener('click', () => {
                const decisions = Object.entries(draft.decisions).map(([name, verdict]) => ({ name, verdict }));
                submitReviewPayload({
                    decisions,
                    comments: draft.comments,
                    note: draft.note,
                });
            });
            artifactActions.append(submitBtn);
        }
    }

    function renderAllModalSections() {
        renderTabs();
        renderMetaBar();
        renderWarnings();
        renderArtifactContent();
        renderFooterActions();
    }

    async function fetchArtifacts(preserveSelection = false) {
        modalLoading = true;
        artifactUpdateBanner.hidden = true;
        setError('');
        renderArtifactContent();
        try {
            const response = await hostFetch('/api/agy/artifacts', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ target: modalNativeTarget, include_content: true }),
            }, modalHost);
            const data = await response.json();
            if (!response.ok || !data.success) {
                throw new Error(data.error || 'Could not load AGY artifacts');
            }
            modalConvId = data.conversation_id || currentHint?.conversation_id || null;
            modalPaneBusy = !!data.pane_busy;
            modalTuiOpen = !!data.tui_artifact_open;
            modalArtifacts = Array.isArray(data.artifacts) ? data.artifacts : [];
            modalLoadedFingerprint = currentTarget === modalTarget ? (currentHint?.fingerprint || null) : null;

            if (modalLoadedFingerprint) {
                viewedStore[`${modalHost}::${modalTarget}`] = modalLoadedFingerprint;
                saveJsonMap(VIEWED_STORAGE_KEY, viewedStore);
            }

            if (!preserveSelection || !modalArtifacts.some(a => a.name === modalSelectedName)) {
                modalSelectedName = modalArtifacts[0]?.name || '';
            }
            const sel = selectedArtifact();
            if (sel && sel.kind === 'text') modalViewMode = 'lines';
            else if (!preserveSelection) modalViewMode = 'read';

            const draft = activeDraft();
            artifactNoteInput.value = draft.note || '';
            autoSizeNote();
        } catch (err) {
            modalArtifacts = [];
            setError(err.message || 'Failed to load artifacts');
        } finally {
            modalLoading = false;
            renderAllModalSections();
        }
    }

    async function openAgyArtifacts() {
        const target = sessionSelect.value;
        if (!target) return;
        const info = targetInfo(target);
        modalHost = info.host;
        modalTarget = target;
        modalNativeTarget = info.window_id || info.nativeTarget;
        modalConvId = currentHint?.conversation_id || null;
        modalSelectedName = '';
        modalViewMode = 'read';
        activeComposer = null;
        disarmReject();
        closeMenus();
        setError('');
        artifactModal.classList.add('show');
        artifactSheet.focus({ preventScroll: true });
        await fetchArtifacts(false);
    }

    async function submitReviewPayload({ decisions, comments, note }, allowQueue = false) {
        if (modalSubmitting) return;
        const cleanComments = (comments || []).map(c => ({
            name: c.name,
            line: c.line || null,
            text: c.text,
        }));
        const body = {
            target: modalNativeTarget,
            conversation_id: modalConvId || null,
            decisions: decisions || [],
            comments: cleanComments,
            note: note || '',
            allow_queue: allowQueue,
        };
        pendingPayload = { decisions, comments, note };
        modalSubmitting = true;
        setError('');
        renderFooterActions();
        try {
            const response = await hostFetch('/api/agy/artifact-review', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify(body),
            }, modalHost);
            const data = await response.json();
            if (!response.ok || !data.success) {
                if (data.busy) {
                    setError(data.error || 'AGY is currently working.', true);
                    return;
                }
                throw new Error(data.error || 'Failed to send artifact review');
            }
            clearDraftForCurrentModal();
            if (typeof showStatus === 'function') {
                showStatus(data.queued ? 'REVIEW QUEUED IN AGY' : 'REVIEW SENT TO AGY', 'success');
            }
            if (currentTarget === modalTarget) {
                currentHint = null;
            }
            closeModal();
            if (typeof captureOutput === 'function') {
                setTimeout(captureOutput, 180);
                captureOutput();
            }
        } catch (err) {
            setError(err.message || 'Could not submit review');
        } finally {
            modalSubmitting = false;
            if (isOpen()) renderFooterActions();
        }
    }

    async function openNativeTuiArtifact() {
        closeMenus();
        try {
            const response = await hostFetch('/api/send-key', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ key: 'C-r', session: modalNativeTarget }),
            }, modalHost);
            const data = await response.json();
            if (!response.ok || !data.success) {
                throw new Error(data.error || 'Could not send Ctrl+R');
            }
            if (typeof showStatus === 'function') showStatus('OPENED AGY /artifact', 'success');
            closeModal();
            if (typeof captureOutput === 'function') setTimeout(captureOutput, 200);
        } catch (err) {
            setError(err.message || 'Could not open /artifact in terminal');
        }
    }

    // Event wiring
    artifactBar.addEventListener('click', () => { openAgyArtifacts(); });
    artifactCloseBtn.addEventListener('click', closeModal);
    artifactModal.addEventListener('click', (e) => {
        if (e.target === artifactModal) closeModal();
        else if (!e.target.closest('#artifactTocMenu') && !e.target.closest('#artifactTocBtn')
            && !e.target.closest('#artifactMoreMenu') && !e.target.closest('#artifactMoreBtn')) {
            closeMenus();
        }
    });

    artifactModeRead.addEventListener('click', () => {
        if (modalViewMode === 'read') return;
        modalViewMode = 'read';
        closeMenus();
        renderMetaBar();
        renderArtifactContent();
    });
    artifactModeLines.addEventListener('click', () => {
        if (modalViewMode === 'lines') return;
        modalViewMode = 'lines';
        closeMenus();
        renderMetaBar();
        renderArtifactContent();
    });

    artifactTocBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        const next = artifactTocMenu.hidden;
        closeMenus();
        artifactTocMenu.hidden = !next;
        artifactTocBtn.setAttribute('aria-expanded', String(next));
    });

    artifactMoreBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        const next = artifactMoreMenu.hidden;
        closeMenus();
        artifactMoreMenu.hidden = !next;
        artifactMoreBtn.setAttribute('aria-expanded', String(next));
    });

    artifactReloadItem.addEventListener('click', () => {
        closeMenus();
        fetchArtifacts(true);
    });
    artifactUpdateReloadBtn.addEventListener('click', () => {
        fetchArtifacts(true);
    });
    artifactCopyPathItem.addEventListener('click', () => {
        closeMenus();
        const art = selectedArtifact();
        if (!art?.path) return;
        navigator.clipboard?.writeText(art.path).then(() => {
            if (typeof showStatus === 'function') showStatus('COPIED ARTIFACT PATH', 'success');
        }).catch(() => {});
    });
    artifactOpenTuiItem.addEventListener('click', openNativeTuiArtifact);
    artifactClearDraftItem.addEventListener('click', () => {
        closeMenus();
        clearDraftForCurrentModal();
        renderAllModalSections();
    });
    artifactDismissBarItem.addEventListener('click', () => {
        closeMenus();
        if (currentTarget && currentHint) {
            const info = targetInfo(currentTarget);
            dismissedFingerprints.set(`${info.host}::${currentTarget}`, currentHint.fingerprint);
        }
        closeModal();
    });

    function toggleFileVerdict(verdict) {
        const art = selectedArtifact();
        if (!art) return;
        updateActiveDraft(d => {
            if (d.decisions[art.name] === verdict) delete d.decisions[art.name];
            else d.decisions[art.name] = verdict;
        });
        renderTabs();
        renderMetaBar();
        renderFooterActions();
    }
    artifactMarkApprove.addEventListener('click', () => toggleFileVerdict('approved'));
    artifactMarkReject.addEventListener('click', () => toggleFileVerdict('rejected'));

    artifactNoteInput.addEventListener('input', () => {
        autoSizeNote();
        disarmReject();
        updateActiveDraft(d => { d.note = artifactNoteInput.value; });
        renderFooterActions();
    });
    artifactNoteInput.addEventListener('keydown', (e) => {
        e.stopPropagation();
        if (e.key === 'Escape') {
            e.preventDefault();
            artifactNoteInput.blur();
        }
    });

    artifactQueueConfirmBtn.addEventListener('click', () => {
        if (!pendingPayload) return;
        submitReviewPayload(pendingPayload, true);
    });

    window.updateAgyArtifacts = updateAgyArtifacts;
    window.openAgyArtifacts = openAgyArtifacts;
    window.isAgyArtifactModalOpen = isOpen;
    window.handleAgyArtifactKeydown = (e) => {
        if (!isOpen()) return false;
        if (e.key === 'Escape') {
            e.preventDefault();
            if (!artifactTocMenu.hidden || !artifactMoreMenu.hidden) {
                closeMenus();
            } else if (activeComposer) {
                activeComposer = null;
                renderArtifactContent();
            } else {
                closeModal();
            }
            return true;
        }
        return true;
    };
})();
