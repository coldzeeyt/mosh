// Decides when the sounds that come from other people play: messages,
// people joining or leaving your voice channel, their streams, and ringing.
// Sounds for your own actions (mute, deafen, join, leave, Go Live, push to
// talk) are played by the voice engine where the action happens.
import { store } from './store.svelte';
import { voice } from './voice/engine.svelte';
import { sounds, type Loop } from './sounds.svelte';
import { KIND, type Id, type Message } from './types';

let started = false;

/** Do Not Disturb silences messages and calls. */
function dnd() {
	return !!store.me && store.presence(store.me.id) === 'dnd';
}

function onMessage(m: Message) {
	const me = store.me;
	if (!me || m.author.id === me.id || dnd() || voice.selfDeaf) return;
	// Already looking at it: no sound.
	if (store.viewing === m.channel_id && document.hasFocus()) return;
	const ch = store.channels[m.channel_id];
	const direct = ch && (ch.kind === KIND.DM || ch.kind === KIND.GROUP_DM);
	// Every DM counts as a mention for badges; by sound, only a real @ is a mention.
	const named = m.mentions.includes(me.id) || m.mention_everyone;
	if (named) void sounds.play('mention');
	else if (direct) void sounds.play('message');
}

export function startSoundCues() {
	if (started) return;
	started = true;
	sounds.preload();

	store.on((op, d) => {
		if (op === 'message_create') onMessage(d as Message);
		// A call we were ringing out on was declined or timed out.
		if (op === 'call_delete' && d.channel_id === voice.channelId && store.voiceIn(d.channel_id).length <= 1) void sounds.play('call_end');
	});

	$effect.root(() => {
		// People joining, leaving and going live in the channel we're in.
		let channel: Id | null = null;
		let seen = new Map<Id, boolean>(); // user -> streaming
		$effect(() => {
			const cid = voice.channelId;
			const connected = voice.status === 'connected';
			const me = store.me?.id;
			const now = new Map<Id, boolean>();
			for (const v of cid ? store.voiceIn(cid) : []) if (v.user_id !== me) now.set(v.user_id, !!v.self_stream);
			// Joining a channel (or still connecting) sets the baseline without sounds.
			if (cid !== channel || !connected) {
				channel = cid;
				seen = now;
				return;
			}
			if (!voice.selfDeaf) {
				let joined = false,
					left = false,
					live = false,
					ended = false;
				for (const [uid, streaming] of now) {
					if (!seen.has(uid)) joined = true;
					else if (streaming && !seen.get(uid)) live = true;
					else if (!streaming && seen.get(uid)) ended = true;
				}
				for (const uid of seen.keys()) if (!now.has(uid)) left = true;
				// One sound per change, the most important first.
				if (joined) void sounds.play('user_join');
				else if (left) void sounds.play('user_leave');
				else if (live) void sounds.play('stream_start');
				else if (ended) void sounds.play('stream_end');
			}
			seen = now;
		});

		// Ringing out: we're in a DM call, alone, while the others are being rung.
		let ringOut: Loop | null = null;
		$effect(() => {
			const cid = voice.channelId;
			const call = cid ? store.calls[cid] : undefined;
			const me = store.me?.id;
			const ringing = !!call && call.ringing.some((id) => id !== me) && store.voiceIn(cid!).every((v) => v.user_id === me);
			if (ringing && !ringOut) ringOut = sounds.loop('ring_out');
			else if (!ringing && ringOut) {
				ringOut.stop();
				ringOut = null;
			}
		});
	});
}
