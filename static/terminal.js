const URL_RE = /https?:\/\/[^\s"'`<>)\]]+/g;
const IMAGE_RE = /(?<![="\/\w~])(~?\/[\w.\-\/]+\.(?:jpg|jpeg|png|gif|webp|bmp|svg|tiff|tif))(?=[\s&;,)\]"']|$)/gi;
const FILE_RE = /(?<![="\/\w~])(~?\/[\w.\-\/]+\.(?:json|txt|log|csv|xml|yaml|yml|toml|md|ini|cfg))(?=[\s&;,)\]"']|$)/gi;
const URL_CONT_RE = /^[^\s"'`<>)\]]+/;
const NON_URL_START_RE = /^(?:--|—|–|•|●|○|▸|▾|└|├|│|─|╭|╰|>|\*|\[|\()/;

function escapeHtml(text) {
    return text
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;');
}

function splitSegmentsWithRegex(segments, re, kind) {
    const out = [];
    for (const seg of segments) {
        if (seg.link) {
            out.push(seg);
            continue;
        }
        const text = seg.text;
        let lastIdx = 0;
        re.lastIndex = 0;
        let m;
        while ((m = re.exec(text)) !== null) {
            let matched = m[0];
            const start = m.index;
            if (kind === 'url') {
                matched = matched.replace(/[.,;:]+$/, '');
            }
            if (!matched) continue;
            if (start > lastIdx) out.push({ text: text.slice(lastIdx, start) });
            out.push({ text: matched, link: { kind, target: matched } });
            lastIdx = start + matched.length;
        }
        if (lastIdx < text.length) out.push({ text: text.slice(lastIdx) });
    }
    return out;
}

function linkifySegments(text) {
    if (!text) return [];
    let segments = [{ text }];
    segments = splitSegmentsWithRegex(segments, URL_RE, 'url');
    segments = splitSegmentsWithRegex(segments, IMAGE_RE, 'image');
    segments = splitSegmentsWithRegex(segments, FILE_RE, 'file');
    return segments;
}

function renderLinkifiedSegments(segments) {
    let html = '';
    for (const seg of segments) {
        const escapedText = escapeHtml(seg.text);
        if (!seg.link) {
            html += escapedText;
        } else if (seg.link.kind === 'url') {
            html += `<a class="terminal-link" href="${escapeHtml(seg.link.target)}" target="_blank" rel="noopener noreferrer">${escapedText}</a>`;
        } else if (seg.link.kind === 'image') {
            html += `<a class="terminal-link image-link" href="#" data-image-path="${escapeHtml(seg.link.target)}">${escapedText}</a>`;
        } else if (seg.link.kind === 'file') {
            html += `<a class="terminal-link file-link" href="#" data-file-path="${escapeHtml(seg.link.target)}">${escapedText}</a>`;
        }
    }
    return html;
}

// Linkify terminal output: escape HTML, then wrap URLs and image paths in <a> tags
function linkifyTerminalOutput(text) {
    return renderLinkifiedSegments(linkifySegments(text));
}

// tmux's `capture-pane -e` preserves the SGR attributes painted by a
// terminal app. In Light Mode, preserve contrast and background shape while
// converting every ANSI colour to gray so the light view stays monochrome.
// In Dark Mode, render the standard XTerm-color 16/256/truecolor ANSI palette
// on a black (#111318) background matching the localhost X11 xterm display.
const ANSI_16 = [
    [17, 17, 17], [165, 29, 45], [35, 134, 54], [154, 103, 0],
    [36, 87, 197], [143, 42, 163], [8, 127, 140], [196, 196, 196],
    [110, 119, 129], [207, 34, 46], [45, 164, 78], [191, 135, 0],
    [9, 105, 218], [191, 57, 137], [5, 152, 168], [255, 255, 255],
];

// Standard Debian/Ubuntu XTerm-color defaults (color0..color15).
const XTERM_ANSI_16 = [
    [0, 0, 0], [205, 0, 0], [0, 205, 0], [205, 205, 0],
    [0, 0, 238], [205, 0, 205], [0, 205, 205], [229, 229, 229],
    [127, 127, 127], [255, 0, 0], [0, 255, 0], [255, 255, 0],
    [92, 92, 255], [255, 0, 255], [0, 255, 255], [255, 255, 255],
];

function rgbColor(r, g, b) {
    return `rgb(${r},${g},${b})`;
}

function monochromeColor(r, g, b) {
    const shade = Math.round(0.2126 * r + 0.7152 * g + 0.0722 * b);
    return `rgb(${shade},${shade},${shade})`;
}

function ansiColor(index, theme = 'light') {
    if (!Number.isInteger(index) || index < 0 || index > 255) return null;
    const isDark = theme === 'dark';
    if (index < 16) {
        return isDark ? rgbColor(...XTERM_ANSI_16[index]) : monochromeColor(...ANSI_16[index]);
    }
    if (index < 232) {
        const n = index - 16;
        const values = [0, 95, 135, 175, 215, 255];
        const r = values[Math.floor(n / 36)];
        const g = values[Math.floor((n % 36) / 6)];
        const b = values[n % 6];
        return isDark ? rgbColor(r, g, b) : monochromeColor(r, g, b);
    }
    const grey = 8 + (index - 232) * 10;
    return `rgb(${grey},${grey},${grey})`;
}

function freshAnsiState() {
    return {
        fg: null, fgIndex: null, bg: null, bold: false, dim: false, italic: false,
        underline: false, strike: false, reverse: false,
    };
}

function applySgr(state, rawParams, theme = 'light') {
    const isDark = theme === 'dark';
    const values = (rawParams || '0')
        .replace(/:/g, ';')
        .split(';')
        .map(value => value === '' ? 0 : Number(value));
    for (let i = 0; i < values.length; i++) {
        const code = values[i];
        if (code === 0) Object.assign(state, freshAnsiState());
        else if (code === 1) state.bold = true;
        else if (code === 2) state.dim = true;
        else if (code === 3) state.italic = true;
        else if (code === 4 || code === 21) state.underline = true;
        else if (code === 7) state.reverse = true;
        else if (code === 9) state.strike = true;
        else if (code === 22) { state.bold = false; state.dim = false; }
        else if (code === 23) state.italic = false;
        else if (code === 24) state.underline = false;
        else if (code === 27) state.reverse = false;
        else if (code === 29) state.strike = false;
        else if (code >= 30 && code <= 37) {
            state.fgIndex = code - 30;
            state.fg = ansiColor(code - 30, theme);
        } else if (code >= 90 && code <= 97) {
            state.fgIndex = code - 90 + 8;
            state.fg = ansiColor(code - 90 + 8, theme);
        } else if (code === 39) {
            state.fgIndex = null;
            state.fg = null;
        } else if (code >= 40 && code <= 47) state.bg = ansiColor(code - 40, theme);
        else if (code >= 100 && code <= 107) state.bg = ansiColor(code - 100 + 8, theme);
        else if (code === 49) state.bg = null;
        else if ((code === 38 || code === 48) && values[i + 1] === 5) {
            const color = ansiColor(values[i + 2], theme);
            if (code === 38) { state.fgIndex = null; state.fg = color; }
            else state.bg = color;
            i += 2;
        } else if ((code === 38 || code === 48) && values[i + 1] === 2) {
            const rgb = values.slice(i + 2, i + 5);
            if (rgb.length === 3 && rgb.every(v => Number.isInteger(v) && v >= 0 && v <= 255)) {
                const color = isDark
                    ? rgbColor(rgb[0], rgb[1], rgb[2])
                    : monochromeColor(rgb[0], rgb[1], rgb[2]);
                if (code === 38) { state.fgIndex = null; state.fg = color; }
                else state.bg = color;
            }
            i += 4;
        }
    }
}

function ansiStyle(state, theme = 'light') {
    let fg = state.fg;
    let bg = state.bg;
    if (theme === 'dark') {
        // Match xterm's default boldColors behavior: bold + SGR 30..37 promotes to bright 8..15.
        if (state.bold && state.fgIndex !== null && state.fgIndex < 8) {
            fg = rgbColor(...XTERM_ANSI_16[state.fgIndex + 8]);
        }
        if (state.reverse) {
            const oldFg = fg || 'var(--matrix-green)';
            fg = bg || 'var(--terminal-bg)';
            bg = oldFg;
        }
        if (bg && !fg) {
            const match = bg.match(/^rgb\((\d+),(\d+),(\d+)\)$/);
            if (match) {
                const lum = 0.2126 * Number(match[1]) + 0.7152 * Number(match[2]) + 0.0722 * Number(match[3]);
                if (lum >= 128) fg = '#111318';
            }
        }
    } else {
        if (state.reverse) {
            const oldFg = fg || 'var(--matrix-dim)';
            fg = bg || 'var(--terminal-bg)';
            bg = oldFg;
        }
        // Codex normally chooses a composer tint against the terminal's
        // own palette. The web view has a fixed light palette, so supply a
        // black/white foreground when a captured background would
        // otherwise leave default text without reliable contrast.
        if (bg && !fg) {
            const match = bg.match(/^rgb\((\d+),(\d+),(\d+)\)$/);
            if (match) fg = Number(match[1]) < 128 ? '#fff' : '#111';
        }
        // ANSI white includes normal white (palette 7), bright white, and the
        // cream/near-white colors and light-gray status text used by Hermes.
        // Resolve reverse video first so only the displayed foreground changes,
        // never the captured ANSI state.
        const foreground = fg?.match(/^rgb\((\d+),(\d+),(\d+)\)$/);
        if (fg === '#fff' || fg === 'var(--terminal-bg)'
                || (foreground && Number(foreground[1]) >= 188)) {
            fg = '#000';
            // Keep formerly white-on-dark highlights legible as black-on-light.
            const background = bg?.match(/^rgb\((\d+),(\d+),(\d+)\)$/);
            if (background && Number(background[1]) < 128) {
                const shade = 255 - Number(background[1]);
                bg = `rgb(${shade},${shade},${shade})`;
            } else if (bg === 'var(--matrix-dim)') {
                bg = 'var(--terminal-bg)';
            }
        }
    }
    const css = [];
    if (fg) css.push(`color:${fg}`);
    if (bg) css.push(`background-color:${bg}`);
    if (state.bold) css.push('font-weight:700');
    if (state.dim) css.push('opacity:.65');
    if (state.italic) css.push('font-style:italic');
    const decorations = [];
    if (state.underline) decorations.push('underline');
    if (state.strike) decorations.push('line-through');
    if (decorations.length) css.push(`text-decoration:${decorations.join(' ')}`);
    return css.join(';');
}

const AGY_PROMPT_FG = ansiColor(4);
const AGY_THOUGHT_FG = ansiColor(7);
const AGY_TOOL_FGS = new Set([ansiColor(1), ansiColor(2), ansiColor(3)]);
const AGY_TOOL_INDICES = new Set([1, 2, 3]);

function parseTerminalLine(text, state = freshAnsiState(), meta = null, theme = 'light') {
    const runs = [];
    let plain = '';

    const flush = () => {
        if (!plain) return;
        runs.push({
            text: plain,
            style: ansiStyle(state, theme),
            underline: state.underline,
            styled: Boolean(state.underline || state.fg !== null || state.bg !== null),
        });
        plain = '';
    };

    for (let i = 0; i < text.length;) {
        if (text.charCodeAt(i) !== 0x1b) {
            // Carriage return and backspace are cursor operations, not
            // printable output. Newline and tab remain ordinary text.
            const ch = text[i];
            if (ch !== '\r' && ch !== '\b') {
                plain += ch;
                if (meta) {
                    meta.plain += ch;
                    if (ch !== ' ' && ch !== '\t' && ch !== '\n') {
                        const isSgr37 = state.fgIndex === 7 || state.fg === AGY_THOUGHT_FG;
                        if (!meta.seenChar) {
                            meta.seenChar = true;
                            meta.firstFg = state.fg;
                            meta.firstFgIndex = state.fgIndex;
                            meta.firstBold = state.bold;
                            meta.allSgr37 = isSgr37;
                        } else if (meta.allSgr37 && !isSgr37) {
                            meta.allSgr37 = false;
                        }
                    }
                }
            }
            i += 1;
            continue;
        }

        flush();
        if (text[i + 1] === '[') {
            let end = i + 2;
            while (end < text.length) {
                const code = text.charCodeAt(end);
                if (code >= 0x40 && code <= 0x7e) break;
                end += 1;
            }
            if (end >= text.length) break;
            if (text[end] === 'm') applySgr(state, text.slice(i + 2, end), theme);
            i = end + 1;
            continue;
        }
        if (text[i + 1] === ']') {
            let end = i + 2;
            while (end < text.length && text.charCodeAt(end) !== 0x07
                    && !(text.charCodeAt(end) === 0x1b && text[end + 1] === '\\')) {
                end += 1;
            }
            i = end < text.length
                ? end + (text.charCodeAt(end) === 0x07 ? 1 : 2)
                : text.length;
            continue;
        }
        // Charset selectors have an intermediate plus a final byte;
        // other ESC controls are two bytes.
        i += ['(', ')', '*', '+', '-', '.', '/'].includes(text[i + 1]) ? 3 : 2;
    }
    flush();
    return runs;
}

function renderRunsToHtml(runs, urlOverride = null) {
    let html = '';
    for (let idx = 0; idx < runs.length; idx++) {
        const run = runs[idx];
        let segments;
        if (urlOverride && urlOverride.runIdx === idx) {
            segments = [];
            if (urlOverride.start > 0) {
                segments.push(...linkifySegments(run.text.slice(0, urlOverride.start)));
            }
            if (urlOverride.end > urlOverride.start) {
                segments.push({
                    text: run.text.slice(urlOverride.start, urlOverride.end),
                    link: { kind: 'url', target: urlOverride.target },
                });
            }
            if (urlOverride.end < run.text.length) {
                segments.push(...linkifySegments(run.text.slice(urlOverride.end)));
            }
        } else {
            segments = linkifySegments(run.text);
        }
        const rendered = renderLinkifiedSegments(segments);
        html += run.style ? `<span class="ansi-run" style="${run.style}">${rendered}</span>` : rendered;
    }
    return html;
}

function renderTerminalOutput(text, state = freshAnsiState(), meta = null, theme = 'light') {
    return renderRunsToHtml(parseTerminalLine(text, state, meta, theme));
}

function endsWithUrlConnector(url) {
    if (/[.\-_?=&%#:~+]$/.test(url)) return true;
    const afterScheme = url.replace(/^https?:\/\//i, '');
    return !afterScheme.includes('.');
}

function hasUrlSyntax(token) {
    return /[/?=&%#_~]|\.[a-z0-9]|\d[a-z]|[a-z]\d/i.test(token);
}

function findTrailingUrl(runs) {
    let lastIdx = -1;
    for (let i = runs.length - 1; i >= 0; i--) {
        if (/\S/.test(runs[i].text)) {
            lastIdx = i;
            break;
        }
    }
    if (lastIdx < 0) return null;
    const run = runs[lastIdx];
    const trimmed = run.text.replace(/[ \t]+$/, '');
    if (trimmed.length !== run.text.length) return null;
    URL_RE.lastIndex = 0;
    let lastMatch = null;
    let m;
    while ((m = URL_RE.exec(run.text)) !== null) {
        lastMatch = m;
    }
    if (!lastMatch || lastMatch.index + lastMatch[0].length !== run.text.length) return null;
    return {
        runIdx: lastIdx,
        start: lastMatch.index,
        end: run.text.length,
        text: lastMatch[0],
        style: run.style,
        underline: run.underline,
        styled: run.styled,
    };
}

function findLeadingToken(runs) {
    let totalIndent = 0;
    for (let i = 0; i < runs.length; i++) {
        const text = runs[i].text;
        const m = text.match(/^[ \t]*/);
        const wsLen = m ? m[0].length : 0;
        if (wsLen === text.length) {
            totalIndent += wsLen;
            continue;
        }
        totalIndent += wsLen;
        const rest = text.slice(wsLen);
        const tokenMatch = rest.match(URL_CONT_RE);
        if (!tokenMatch) return null;
        const token = tokenMatch[0];
        let reachesLineEnd = wsLen + token.length === text.length;
        if (reachesLineEnd) {
            for (let j = i + 1; j < runs.length; j++) {
                if (/\S/.test(runs[j].text)) {
                    reachesLineEnd = false;
                    break;
                }
            }
        }
        return {
            runIdx: i,
            start: wsLen,
            end: wsLen + token.length,
            token,
            restHasSpace: /\s/.test(rest),
            totalIndent,
            reachesLineEnd,
            style: runs[i].style,
            underline: runs[i].underline,
            styled: runs[i].styled,
        };
    }
    return null;
}

// Reassemble URLs wrapped across consecutive terminal lines (e.g. TUI underlined
// links with 2-space continuation indents, colored code-span URLs, or hard-wrapped
// shell output). Returns a Map<lineIdx, { runIdx, start, end, target }>.
function resolveMultilineUrls(parsedLines) {
    const overrides = new Map();
    for (let i = 0; i < parsedLines.length; i++) {
        const startInfo = findTrailingUrl(parsedLines[i].runs);
        if (!startInfo) continue;

        const pieces = [{
            lineIdx: i,
            runIdx: startInfo.runIdx,
            start: startInfo.start,
            end: startInfo.end,
            text: startInfo.text,
        }];
        let accumulated = startInfo.text;
        const urlStyle = startInfo.style;
        const urlUnderline = startInfo.underline;
        const urlStyled = startInfo.styled;
        let prevLineIdx = i;

        for (let nextIdx = i + 1; nextIdx < parsedLines.length; nextIdx++) {
            const nextLine = parsedLines[nextIdx];
            const lead = findLeadingToken(nextLine.runs);
            if (!lead) break;
            if (/^https?:\/\//i.test(lead.token) || NON_URL_START_RE.test(lead.token)) break;

            const prevPlainLen = parsedLines[prevLineIdx].plain.length;
            const prevRuns = parsedLines[prevLineIdx].runs;
            const sameDedicatedStyle = urlStyled && lead.style === urlStyle && !lead.restHasSpace;
            let isContinuation = false;

            if (urlUnderline && sameDedicatedStyle) {
                // Dedicated underlined link run (AGY, Claude, Pi markdown links)
                isContinuation = true;
            } else if (sameDedicatedStyle && nextLine.rowClass !== 'agy-prompt') {
                // Dedicated colored run (e.g. inline code URL) distinct from prose
                const hasOtherStyle = prevRuns.some(r => r.style !== urlStyle && /\S/.test(r.text))
                    || nextLine.runs.some(r => r.style !== urlStyle && /\S/.test(r.text));
                if (hasOtherStyle || endsWithUrlConnector(accumulated) || hasUrlSyntax(lead.token)) {
                    isContinuation = true;
                }
            } else if (lead.totalIndent === 0) {
                // Column-0 hard wrap at pane edge
                if (prevPlainLen >= 78 || endsWithUrlConnector(accumulated)
                        || (prevPlainLen >= 72 && hasUrlSyntax(lead.token))) {
                    isContinuation = true;
                }
            } else {
                // Indented unstyled / uniform-style wrap (e.g. long URL in prompt)
                if (endsWithUrlConnector(accumulated)
                        || (accumulated.endsWith('/') && hasUrlSyntax(lead.token))
                        || (prevPlainLen >= 74 && hasUrlSyntax(lead.token))) {
                    isContinuation = true;
                }
            }

            if (!isContinuation) break;

            pieces.push({
                lineIdx: nextIdx,
                runIdx: lead.runIdx,
                start: lead.start,
                end: lead.end,
                text: lead.token,
            });
            accumulated += lead.token;
            prevLineIdx = nextIdx;
            if (!lead.reachesLineEnd) break;
        }

        if (pieces.length > 1) {
            const trimmed = accumulated.replace(/[.,;:]+$/, '');
            let drop = accumulated.length - trimmed.length;
            while (drop > 0 && pieces.length > 0) {
                const last = pieces[pieces.length - 1];
                const len = last.end - last.start;
                if (drop >= len) {
                    drop -= len;
                    pieces.pop();
                } else {
                    last.end -= drop;
                    last.text = last.text.slice(0, last.text.length - drop);
                    drop = 0;
                }
            }
            if (pieces.length > 1 && trimmed) {
                for (const piece of pieces) {
                    overrides.set(piece.lineIdx, {
                        runIdx: piece.runIdx,
                        start: piece.start,
                        end: piece.end,
                        target: trimmed,
                    });
                }
            }
            const lastLineIdx = pieces.length ? pieces[pieces.length - 1].lineIdx : prevLineIdx;
            i = lastLineIdx;
        }
    }
    return overrides;
}

// AGY prints thoughts and tool metadata in SGR 37 (`\x1b[37m`) and immediately
// starts the assistant reply on the next 2-space-indented row in default
// foreground with no blank line. Track the turn phase across rows so the CSS
// layer can mute the thought/tool trace and visually anchor the reply start.
function classifyAgyRow(meta, phase) {
    const plain = meta.plain;
    const trimmed = plain.trim();
    if (!trimmed) {
        return {
            phase,
            rowClass: phase === 'prompt' || phase === 'trace' ? 'agy-trace-blank' : '',
        };
    }
    const atCol0 = !plain.startsWith(' ');
    if (atCol0 && /^─{20,}$/.test(trimmed)) {
        return { phase: 'idle', rowClass: '' };
    }
    if (atCol0 && /^─+\s*Conversation compacted\s*─+$/.test(trimmed)) {
        return { phase: 'trace', rowClass: 'agy-trace' };
    }
    if (/^\s*(\? for shortcuts|esc to cancel|Press \S+ to edit queued messages)\s{2,}\S/.test(plain)) {
        return { phase: 'idle', rowClass: '' };
    }
    const isPromptFg = meta.firstFgIndex === 4 || meta.firstFg === AGY_PROMPT_FG;
    const isToolFg = AGY_TOOL_INDICES.has(meta.firstFgIndex) || AGY_TOOL_FGS.has(meta.firstFg);
    if ((plain.startsWith('> ') && isPromptFg)
            || (phase === 'prompt' && plain.startsWith('  ') && isPromptFg && meta.firstBold)) {
        return { phase: 'prompt', rowClass: 'agy-prompt' };
    }
    const isThoughtHdr = atCol0 && /^[▸▾○]\s+Thought for\b/.test(trimmed);
    const isTool = atCol0 && /^[●○]\s+\S/.test(trimmed) && isToolFg;
    const isMoreActions = atCol0 && /^…\s+\d+\s+more action/.test(trimmed);
    const isSpinner = atCol0 && /^[\u2800-\u28FF]\s+\S.+\.\.\.$/.test(trimmed);
    const isTip = atCol0 && trimmed.startsWith('└ Tip:');
    const isOrphanTrace = phase === 'idle' && meta.allSgr37
        && ((plain.startsWith('  ') && trimmed.endsWith('...')) || trimmed.endsWith('expand)'));
    const isSgr37Trace = (phase === 'prompt' || phase === 'trace') && meta.allSgr37;
    if (isThoughtHdr || isTool || isMoreActions || isSpinner || isTip || isOrphanTrace || isSgr37Trace) {
        const isThoughtBody = (isSgr37Trace || isOrphanTrace) && plain.startsWith('  ') && !isThoughtHdr;
        return {
            phase: 'trace',
            rowClass: isThoughtBody ? 'agy-trace agy-thought-body' : 'agy-trace',
        };
    }
    if ((phase === 'prompt' || phase === 'trace') && plain.startsWith('  ')) {
        return { phase: 'reply', rowClass: 'agy-reply agy-reply-start' };
    }
    if (phase === 'reply') {
        if (meta.allSgr37 && (trimmed === '(ctrl+o to expand)' || trimmed === 'Sources:')) {
            return { phase: 'reply', rowClass: 'agy-trace' };
        }
        return { phase: 'reply', rowClass: 'agy-reply' };
    }
    return { phase: 'idle', rowClass: '' };
}

// Reuse both parsed ANSI runs and DOM rows. A changing timer must not replace
// the transcript above it. The incoming ANSI state is part of the cache key:
// tmux can leave an attribute active across a newline.
class TerminalRenderer {
    constructor(element, { theme = 'light' } = {}) {
        this.element = element;
        this.theme = theme === 'dark' ? 'dark' : 'light';
        this.rows = [];
        this.cache = new Map();
        this.text = null;
        this.following = true;
    }

    setTheme(theme) {
        const next = theme === 'dark' ? 'dark' : 'light';
        if (this.theme === next) return;
        this.theme = next;
        const previousText = this.text;
        const wasFollowing = this.following;
        this.element.replaceChildren();
        this.rows = [];
        this.cache.clear();
        this.text = null;
        if (previousText !== null) {
            this.render(previousText, wasFollowing);
        }
    }

    reset() {
        this.element.replaceChildren();
        this.rows = [];
        this.cache.clear();
        this.text = null;
        this.following = true;
    }

    render(text, follow = false) {
        if (text === this.text) return false;
        const element = this.element;
        const atBottom = follow || element.scrollHeight - element.scrollTop <= element.clientHeight + 50;
        this.following = atBottom;
        const oldScrollTop = element.scrollTop;
        const available = new Map();
        for (const row of this.rows) {
            if (!available.has(row.key)) available.set(row.key, []);
            available.get(row.key).push(row);
        }
        const lines = text.split('\n');
        if (lines.at(-1) === '') lines.pop();
        const nextCache = new Map();
        let state = freshAnsiState();
        let agyPhase = 'idle';
        const theme = this.theme;
        const parsedLines = lines.map(line => {
            const baseKey = theme + '\0' + agyPhase + '\0' + JSON.stringify(state) + '\0' + line;
            let parsed = this.cache.get(baseKey) || nextCache.get(baseKey);
            if (!parsed) {
                const stateCopy = { ...state };
                const meta = { plain: '', seenChar: false, firstFg: null, firstFgIndex: null, firstBold: false, allSgr37: false };
                const runs = parseTerminalLine(line, stateCopy, meta, theme);
                const { phase: nextPhase, rowClass } = classifyAgyRow(meta, agyPhase);
                const defaultHtml = renderRunsToHtml(runs);
                parsed = {
                    baseKey,
                    runs,
                    plain: meta.plain,
                    defaultHtml,
                    endState: stateCopy,
                    nextPhase,
                    rowClass,
                };
            }
            state = { ...parsed.endState };
            agyPhase = parsed.nextPhase;
            nextCache.set(baseKey, parsed);
            return parsed;
        });

        const urlOverrides = resolveMultilineUrls(parsedLines);
        const rows = parsedLines.map((parsed, idx) => {
            const override = urlOverrides.get(idx) || null;
            const key = override
                ? `${parsed.baseKey}\0url:${override.runIdx}:${override.start}:${override.end}:${override.target}`
                : parsed.baseKey;
            const reused = available.get(key)?.shift();
            if (reused) return reused;
            const html = override ? renderRunsToHtml(parsed.runs, override) : parsed.defaultHtml;
            const node = document.createElement('div');
            node.className = parsed.rowClass ? `terminal-line ${parsed.rowClass}` : 'terminal-line';
            node.innerHTML = html || '<br>';
            return { key, element: node };
        });

        // Remove expired rows before inserting, so scrollback shifting by one
        // line doesn't move every retained row through the DOM.
        const keep = new Set(rows.map(row => row.element));
        // A capture starting earlier can change the first visible row's
        // incoming ANSI state and replace its DOM node. Anchor to the first
        // surviving row, measuring its position before any nodes are removed.
        const anchor = atBottom ? null : this.rows.find(row =>
            keep.has(row.element)
            && row.element.offsetTop + row.element.offsetHeight > oldScrollTop);
        const anchorTop = anchor?.element.getBoundingClientRect().top;
        for (const child of [...element.childNodes]) {
            if (!keep.has(child)) child.remove();
        }
        let cursor = element.firstChild;
        for (const row of rows) {
            if (row.element !== cursor) element.insertBefore(row.element, cursor);
            else cursor = cursor.nextSibling;
        }
        this.rows = rows;
        this.cache = nextCache;
        this.text = text;

        if (atBottom) element.scrollTop = element.scrollHeight;
        else if (anchor?.element.isConnected) {
            element.scrollTop = oldScrollTop + anchor.element.getBoundingClientRect().top - anchorTop;
        }
        return true;
    }
}

// Completion-based scheduling prevents overlapping requests. Visibility and
// target changes abort the old generation, whose responses must be ignored.
class AdaptivePoller {
    constructor(task, { active = 1000, idle = 5000, maximum = 30000, retry = 3000 } = {}) {
        this.task = task;
        this.active = active;
        this.idle = idle;
        this.maximum = maximum;
        this.retry = retry;
        this.failures = 0;
        this.delay = active;
        this.generation = 0;
        this.running = false;
        this.pending = false;
        this.timer = null;
        this.controller = null;
        this.flight = null;
        this.waiters = [];
    }

    start() {
        this.stop();
        this.running = true;
        this.delay = this.active;
        this.failures = 0;
        return this.request();
    }

    stop() {
        this.running = false;
        this.pending = false;
        this.generation++;
        clearTimeout(this.timer);
        this.controller?.abort();
        this.waiters.splice(0).forEach(resolve => resolve());
    }

    request() {
        if (!this.running) return Promise.resolve();
        clearTimeout(this.timer);
        if (this.flight) {
            this.pending = true;
            return new Promise(resolve => this.waiters.push(resolve));
        }
        const generation = this.generation;
        const controller = this.controller = new AbortController();
        const current = () => this.running && generation === this.generation && !controller.signal.aborted;
        const timeout = setTimeout(() => controller.abort(), 10000);
        this.flight = Promise.resolve().then(() => this.task(controller.signal, current))
            .then(busy => {
                if (current()) {
                    this.failures = 0;
                    this.delay = busy ? this.active : this.idle;
                }
            })
            .catch(() => {
                if (this.running && generation === this.generation) {
                    this.delay = Math.min(this.maximum, this.retry * 2 ** Math.min(this.failures++, 5));
                }
            })
            .finally(() => {
                clearTimeout(timeout);
                this.flight = null;
                if (!this.running) return;
                const delay = this.pending ? 0 : this.delay;
                this.pending = false;
                this.timer = setTimeout(() => {
                    const waiters = this.waiters.splice(0);
                    this.request().then(() => waiters.forEach(resolve => resolve()));
                }, delay);
            });
        return this.flight;
    }
}
