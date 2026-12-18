// Message markdown -> safe HTML. Supports **bold**, *italic*, __underline__,
// ~~strike~~, `code`, ```code blocks``` (highlighted), ||spoilers||, > quotes,
// <@id> mentions, @everyone/@here and bare links. Everything else is escaped.
import hljs from 'highlight.js/lib/core';
import bash from 'highlight.js/lib/languages/bash';
import c from 'highlight.js/lib/languages/c';
import cpp from 'highlight.js/lib/languages/cpp';
import csharp from 'highlight.js/lib/languages/csharp';
import css from 'highlight.js/lib/languages/css';
import diff from 'highlight.js/lib/languages/diff';
import go from 'highlight.js/lib/languages/go';
import java from 'highlight.js/lib/languages/java';
import javascript from 'highlight.js/lib/languages/javascript';
import json from 'highlight.js/lib/languages/json';
import kotlin from 'highlight.js/lib/languages/kotlin';
import lua from 'highlight.js/lib/languages/lua';
import markdown from 'highlight.js/lib/languages/markdown';
import php from 'highlight.js/lib/languages/php';
import python from 'highlight.js/lib/languages/python';
import ruby from 'highlight.js/lib/languages/ruby';
import rust from 'highlight.js/lib/languages/rust';
import sql from 'highlight.js/lib/languages/sql';
import swift from 'highlight.js/lib/languages/swift';
import typescript from 'highlight.js/lib/languages/typescript';
import xml from 'highlight.js/lib/languages/xml';
import yaml from 'highlight.js/lib/languages/yaml';
import ini from 'highlight.js/lib/languages/ini';

const langs: Record<string, any> = { bash, c, cpp, csharp, css, diff, go, java, javascript, json, kotlin, lua, markdown, php, python, ruby, rust, sql, swift, typescript, xml, yaml, ini };
for (const [k, v] of Object.entries(langs)) hljs.registerLanguage(k, v);
hljs.registerAliases(['sh', 'shell', 'zsh'], { languageName: 'bash' });
hljs.registerAliases(['js', 'jsx', 'mjs'], { languageName: 'javascript' });
hljs.registerAliases(['ts', 'tsx'], { languageName: 'typescript' });
hljs.registerAliases(['py'], { languageName: 'python' });
hljs.registerAliases(['rs'], { languageName: 'rust' });
hljs.registerAliases(['html', 'svg', 'vue', 'svelte'], { languageName: 'xml' });
hljs.registerAliases(['yml'], { languageName: 'yaml' });
hljs.registerAliases(['toml'], { languageName: 'ini' });
hljs.registerAliases(['cs'], { languageName: 'csharp' });
hljs.registerAliases(['kt'], { languageName: 'kotlin' });
hljs.registerAliases(['md'], { languageName: 'markdown' });
hljs.registerAliases(['c++', 'h', 'hpp'], { languageName: 'cpp' });

export interface MdContext {
	/** Display name for a mentioned user id, or null if unknown. */
	mention: (id: string) => string | null;
	/** Whether a mention id refers to the current user. */
	isMe: (id: string) => boolean;
}

export function escapeHtml(s: string): string {
	return s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);
}

function highlight(code: string, lang: string): string {
	const l = lang.toLowerCase();
	if (l && hljs.getLanguage(l)) {
		try {
			return hljs.highlight(code, { language: l, ignoreIllegals: true }).value;
		} catch {}
	}
	return escapeHtml(code);
}

const INLINE =
	/(`+)([\s\S]*?[^`])\1(?!`)|\|\|([\s\S]+?)\|\||\*\*([\s\S]+?)\*\*(?!\*)|__([\s\S]+?)__(?!_)|\*(?![\s*])([\s\S]*?[^\s\\])\*(?!\*)|(?<![A-Za-z0-9_])_(?![\s_])([\s\S]*?[^\s\\])_(?![A-Za-z0-9_])|~~([\s\S]+?)~~|<@(\d{1,20})>|<(https?:\/\/[^\s>]+)>|(https?:\/\/[^\s<]+[^\s<.,:;"')\]!?*_~|])|(@everyone|@here)(?![A-Za-z0-9])/;

function inline(src: string, ctx: MdContext, depth = 0): string {
	if (depth > 8) return escapeHtml(src);
	let out = '';
	let rest = src;
	while (rest.length) {
		const m = INLINE.exec(rest);
		if (!m) {
			out += escapeHtml(rest);
			break;
		}
		out += escapeHtml(rest.slice(0, m.index));
		rest = rest.slice(m.index + m[0].length);
		const r = (s: string) => inline(s, ctx, depth + 1);
		if (m[1]) out += `<code class="inline">${escapeHtml(m[2].replace(/^ (.*) $/, '$1'))}</code>`;
		else if (m[3] !== undefined) out += `<span class="spoiler" tabindex="0" role="button" aria-label="Spoiler, press to reveal">${r(m[3])}</span>`;
		else if (m[4] !== undefined) out += `<strong>${r(m[4])}</strong>`;
		else if (m[5] !== undefined) out += `<u>${r(m[5])}</u>`;
		else if (m[6] !== undefined) out += `<em>${r(m[6])}</em>`;
		else if (m[7] !== undefined) out += `<em>${r(m[7])}</em>`;
		else if (m[8] !== undefined) out += `<s>${r(m[8])}</s>`;
		else if (m[9]) {
			const name = ctx.mention(m[9]);
			const me = ctx.isMe(m[9]) ? ' me' : '';
			out += `<span class="mention${me}" data-user="${m[9]}">@${escapeHtml(name ?? 'unknown')}</span>`;
		} else if (m[10] || m[11]) {
			const url = m[10] || m[11];
			out += `<a href="${escapeHtml(url)}" target="_blank" rel="noopener noreferrer nofollow">${escapeHtml(url)}</a>`;
		} else if (m[12]) out += `<span class="mention everyone">${m[12]}</span>`;
	}
	return out;
}

function blocks(text: string, ctx: MdContext): string {
	// Group consecutive "> " lines into quotes.
	const lines = text.split('\n');
	let html = '';
	let quote: string[] = [];
	let para: string[] = [];
	const flushPara = () => {
		if (para.length) html += inline(para.join('\n'), ctx).replace(/\n/g, '<br>');
		para = [];
	};
	const flushQuote = () => {
		if (quote.length) html += `<blockquote>${inline(quote.join('\n'), ctx).replace(/\n/g, '<br>')}</blockquote>`;
		quote = [];
	};
	for (const line of lines) {
		const q = /^>\s?(.*)$/.exec(line);
		if (q && !line.startsWith('>>')) {
			if (para.length) {
				flushPara();
				html += '<br>';
			}
			quote.push(q[1]);
		} else {
			flushQuote();
			para.push(line);
		}
	}
	flushQuote();
	flushPara();
	return html;
}

export function render(text: string, ctx: MdContext): string {
	let html = '';
	const re = /```(?:([\w+#.-]{1,20})\n)?([\s\S]*?)```/g;
	let last = 0;
	let m: RegExpExecArray | null;
	while ((m = re.exec(text))) {
		const before = text.slice(last, m.index).replace(/\n$/, '');
		if (before) html += blocks(before, ctx);
		const lang = m[1] ?? '';
		const code = m[2].replace(/^\n/, '').replace(/\n$/, '');
		html += `<pre class="codeblock"><code class="hljs${lang ? ' language-' + escapeHtml(lang) : ''}">${highlight(code, lang)}</code></pre>`;
		last = m.index + m[0].length;
		if (text[last] === '\n') last++;
	}
	const tail = text.slice(last);
	if (tail) html += blocks(tail, ctx);
	return html;
}

/** True when a message is only 1–3 emoji (shown larger). */
export function emojiOnly(text: string): boolean {
	const t = text.trim();
	if (!t || t.length > 40) return false;
	const stripped = t.replace(/\p{Extended_Pictographic}(\u{FE0F}|\u{200D}\p{Extended_Pictographic}|[\u{1F3FB}-\u{1F3FF}])*/gu, 'E').replace(/\s/g, '');
	return /^E{1,3}$/.test(stripped);
}

/** Plain-text preview (for replies and notifications). */
export function plain(text: string, mention: (id: string) => string | null): string {
	return text
		.replace(/<@(\d+)>/g, (_, id) => '@' + (mention(id) ?? 'unknown'))
		.replace(/\|\|[\s\S]+?\|\|/g, '▒▒▒▒')
		.replace(/```[\w+#.-]*\n?/g, '')
		.replace(/[*_~`]{1,3}/g, '')
		.replace(/\s+/g, ' ')
		.trim();
}
