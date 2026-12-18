// Screen-level UI state: dialogs, menus, drawers, toasts.
import type { Component } from 'svelte';
import type { Id } from './types';

export interface MenuItem {
	label: string;
	icon?: Component<any>;
	danger?: boolean;
	disabled?: boolean;
	checked?: boolean;
	action?: () => void;
	separator?: boolean;
	/** Render a 0..max slider instead of a button (per-user volume). */
	slider?: { value: number; max: number; oninput: (v: number) => void };
}

export type Dialog =
	| { kind: 'add-server' }
	| { kind: 'invite'; serverId: Id }
	| { kind: 'new-dm' }
	| { kind: 'channel'; serverId: Id; channelId?: Id; parentId?: Id | null; type?: number }
	| { kind: 'user-settings'; tab?: string }
	| { kind: 'server-settings'; serverId: Id; tab?: string }
	| { kind: 'confirm'; title: string; body: string; confirm: string; danger?: boolean; run: () => Promise<void> | void }
	| { kind: 'timeout'; serverId: Id; userId: Id }
	| { kind: 'image'; src: string; name: string };

class Ui {
	dialog = $state<Dialog | null>(null);
	menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
	profile = $state<{ userId: Id; serverId: Id | null; x: number; y: number } | null>(null);
	leftOpen = $state(false);
	rightOpen = $state(false);
	/** Member list visibility on wide screens. */
	showMembers = $state(true);
	toasts = $state<{ id: number; text: string; error?: boolean }[]>([]);
	private n = 0;

	open(d: Dialog) {
		this.menu = null;
		this.profile = null;
		this.dialog = d;
	}
	close() {
		this.dialog = null;
	}
	openMenu(e: MouseEvent | { clientX: number; clientY: number }, items: MenuItem[]) {
		if ('preventDefault' in e) e.preventDefault();
		this.profile = null;
		this.menu = { x: e.clientX, y: e.clientY, items: items.filter((i) => i) };
	}
	openProfile(e: MouseEvent, userId: Id, serverId: Id | null) {
		e.stopPropagation();
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		this.menu = null;
		this.profile = { userId, serverId, x: r.right + 8, y: r.top };
	}
	toast(text: string, error = false) {
		const id = ++this.n;
		this.toasts.push({ id, text, error });
		setTimeout(() => (this.toasts = this.toasts.filter((t) => t.id !== id)), error ? 6000 : 3500);
	}
	error(e: unknown) {
		this.toast(e instanceof Error ? e.message : String(e), true);
	}
}

export const ui = new Ui();

const THEME_KEY = 'mosh.theme';
export type Theme = 'white' | 'cream' | 'dark';
export function getTheme(): Theme {
	return (localStorage.getItem(THEME_KEY) as Theme) || 'white';
}
export function setTheme(t: Theme) {
	localStorage.setItem(THEME_KEY, t);
	document.documentElement.dataset.theme = t;
	const meta = document.querySelector('meta[name="theme-color"]');
	meta?.setAttribute('content', getComputedStyle(document.documentElement).getPropertyValue('--bg').trim());
}
