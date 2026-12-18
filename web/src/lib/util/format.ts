export function initials(name: string): string {
	const parts = name.trim().split(/\s+/).filter(Boolean);
	if (parts.length === 0) return '?';
	if (parts.length === 1) return Array.from(parts[0]).slice(0, 2).join('').toUpperCase();
	return (Array.from(parts[0])[0] + Array.from(parts[1])[0]).toUpperCase();
}

/** A stable, muted color for a user with no avatar. */
export function avatarColor(id: string): string {
	const palette = ['#5a6b7d', '#7a5c4f', '#4f6f5c', '#6b5b7a', '#7a6a3f', '#3f6a7a', '#7a4f5f', '#55606e'];
	let h = 0;
	for (const ch of id) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
	return palette[h % palette.length];
}

const timeFmt = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' });
const dateFmt = new Intl.DateTimeFormat(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
const fullFmt = new Intl.DateTimeFormat(undefined, { dateStyle: 'full', timeStyle: 'short' });

export function shortTime(d: Date): string {
	return timeFmt.format(d);
}
export function fullTime(d: Date): string {
	return fullFmt.format(d);
}
export function dayLabel(d: Date): string {
	const today = new Date();
	const y = new Date();
	y.setDate(today.getDate() - 1);
	if (d.toDateString() === today.toDateString()) return 'Today';
	if (d.toDateString() === y.toDateString()) return 'Yesterday';
	return dateFmt.format(d);
}
export function stamp(d: Date): string {
	const today = new Date();
	if (d.toDateString() === today.toDateString()) return `Today at ${timeFmt.format(d)}`;
	const y = new Date();
	y.setDate(today.getDate() - 1);
	if (d.toDateString() === y.toDateString()) return `Yesterday at ${timeFmt.format(d)}`;
	return `${dateFmt.format(d)} ${timeFmt.format(d)}`;
}
export function fileSize(n: number): string {
	if (n < 1024) return `${n} B`;
	if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
	return `${(n / 1024 / 1024).toFixed(1)} MB`;
}
