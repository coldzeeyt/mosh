<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { mic, applyOutputDevice, setOutputVolume } from '#lib/voice/audio.svelte.js';
	import { voiceSettings, keyLabel, type InputMode, type StreamPreset } from '#lib/voice/settings.svelte.js';
	import { voice } from '#lib/voice/engine.svelte.js';
	import { PRESETS } from '#lib/voice/video.js';

	const s = voiceSettings.s;
	let inputs = $state<MediaDeviceInfo[]>([]);
	let outputs = $state<MediaDeviceInfo[]>([]);
	let cameras = $state<MediaDeviceInfo[]>([]);
	let preview = $state<MediaStream | null>(null);
	let previewEl: HTMLVideoElement | undefined = $state();
	let camError = $state('');
	let testing = $state(false);
	let binding = $state(false);
	let canPickOutput = $state(true);

	async function listDevices() {
		const all = await navigator.mediaDevices.enumerateDevices();
		inputs = all.filter((d) => d.kind === 'audioinput' && d.deviceId !== 'communications');
		outputs = all.filter((d) => d.kind === 'audiooutput' && d.deviceId !== 'communications');
		cameras = all.filter((d) => d.kind === 'videoinput');
	}

	async function startPreview() {
		stopPreview();
		camError = '';
		try {
			const id = s.videoDevice;
			preview = await navigator.mediaDevices.getUserMedia({
				video: { deviceId: id && id !== 'default' ? { exact: id } : undefined, width: { ideal: 1280 }, height: { ideal: 720 } }
			});
			void listDevices();
		} catch {
			camError = 'No camera found, or access was blocked.';
		}
	}
	function stopPreview() {
		preview?.getTracks().forEach((t) => t.stop());
		preview = null;
	}
	function setCamera(id: string) {
		voiceSettings.set('videoDevice', id);
		if (preview) void startPreview();
		void voice.restartVideo();
	}
	$effect(() => {
		if (previewEl && previewEl.srcObject !== preview) previewEl.srcObject = preview;
	});

	onMount(() => {
		const AC = AudioContext.prototype as AudioContext & { setSinkId?: unknown };
		canPickOutput = typeof AC.setSinkId === 'function' || 'setSinkId' in HTMLMediaElement.prototype;
		void mic.acquire().then(listDevices);
		navigator.mediaDevices.addEventListener('devicechange', listDevices);
	});
	onDestroy(() => {
		navigator.mediaDevices.removeEventListener('devicechange', listDevices);
		mic.setMonitor(false);
		mic.release();
		stopPreview();
	});

	function setInput(id: string) {
		voiceSettings.set('inputDevice', id);
		void mic.restart();
	}
	function setOutput(id: string) {
		voiceSettings.set('outputDevice', id);
		void applyOutputDevice();
	}
	function setProcessing(k: 'noiseSuppression' | 'echoCancellation' | 'autoGain', v: boolean) {
		voiceSettings.set(k, v);
		void mic.restart();
	}
	function toggleTest() {
		testing = !testing;
		mic.setMonitor(testing);
	}
	function bind() {
		binding = true;
		const key = (e: KeyboardEvent) => {
			e.preventDefault();
			e.stopPropagation();
			if (e.code !== 'Escape') voiceSettings.set('pttKey', e.code);
			done();
		};
		const mouse = (e: MouseEvent) => {
			if (e.button < 3) return;
			e.preventDefault();
			voiceSettings.set('pttKey', `Mouse${e.button + 1}`);
			done();
		};
		const done = () => {
			binding = false;
			removeEventListener('keydown', key, true);
			removeEventListener('mousedown', mouse, true);
		};
		addEventListener('keydown', key, true);
		addEventListener('mousedown', mouse, true);
	}

	// Meter: -100..0 dBFS shown on a 0..100% bar.
	let meter = $derived(Math.max(0, Math.min(100, mic.level + 100)));
	let thresholdPct = $derived(s.threshold + 100);
	let over = $derived(mic.level > s.threshold);
</script>

<h2>Voice &amp; video</h2>

<div class="cols">
	<div class="field">
		<label for="vin">Input device</label>
		<select id="vin" value={s.inputDevice} onchange={(e) => setInput(e.currentTarget.value)}>
			<option value="default">Default</option>
			{#each inputs.filter((d) => d.deviceId !== 'default') as d (d.deviceId)}
				<option value={d.deviceId}>{d.label || 'Microphone'}</option>
			{/each}
		</select>
	</div>
	<div class="field">
		<label for="vout">Output device</label>
		<select id="vout" value={s.outputDevice} disabled={!canPickOutput} onchange={(e) => setOutput(e.currentTarget.value)}>
			<option value="default">Default</option>
			{#each outputs.filter((d) => d.deviceId !== 'default') as d (d.deviceId)}
				<option value={d.deviceId}>{d.label || 'Speaker'}</option>
			{/each}
		</select>
		{#if !canPickOutput}<span class="hint">This browser always uses the system output.</span>{/if}
	</div>
	<div class="field">
		<label for="vinv">Input volume: {s.inputVolume}%</label>
		<input id="vinv" type="range" min="0" max="200" value={s.inputVolume} oninput={(e) => { voiceSettings.set('inputVolume', +e.currentTarget.value); mic.setInputVolume(s.inputVolume); }} />
	</div>
	<div class="field">
		<label for="voutv">Output volume: {s.outputVolume}%</label>
		<input id="voutv" type="range" min="0" max="200" value={s.outputVolume} oninput={(e) => { voiceSettings.set('outputVolume', +e.currentTarget.value); setOutputVolume(s.outputVolume); }} />
	</div>
</div>

{#if mic.error}<p class="error">{mic.error}</p>{/if}

<h3>Mic test</h3>
<div class="test">
	<button class="btn" onclick={toggleTest}>{testing ? 'Stop' : 'Check my mic'}</button>
	<div class="meter" aria-hidden="true"><span class="lvl" class:over style:width="{meter}%"></span></div>
</div>
<p class="hint">{testing ? 'You should hear yourself. Use headphones to avoid feedback.' : 'Plays your microphone back to you, after noise suppression.'}</p>

<h3>Input mode</h3>
<div class="radios">
	{#each [['vad', 'Voice activity'], ['ptt', 'Push to talk']] as [id, label] (id)}
		<label class="check"><input type="radio" name="mode" checked={s.mode === id} onchange={() => voiceSettings.set('mode', id as InputMode)} /> <span>{label}</span></label>
	{/each}
</div>

{#if s.mode === 'vad'}
	<div class="field">
		<label for="vth">Sensitivity</label>
		<div class="sens">
			<div class="meter big" aria-hidden="true">
				<span class="lvl" class:over style:width="{meter}%"></span>
				<span class="mark" style:left="{thresholdPct}%"></span>
			</div>
			<input id="vth" type="range" min="-100" max="0" value={s.threshold} oninput={(e) => voiceSettings.set('threshold', +e.currentTarget.value)} />
		</div>
		<span class="hint">You're sent when the bar passes the marker. Green means you would be heard right now.</span>
	</div>
{:else}
	<div class="cols">
		<div class="field">
			<span class="lbl">Shortcut</span>
			<button class="btn keybind" class:listening={binding} onclick={bind}>{binding ? 'Press a key…' : keyLabel(s.pttKey)}</button>
			<span class="hint">Works while Mosh is focused. The desktop app adds a global shortcut.</span>
		</div>
		<div class="field">
			<label for="vpd">Release delay: {s.pttDelay} ms</label>
			<input id="vpd" type="range" min="0" max="1000" step="20" value={s.pttDelay} oninput={(e) => voiceSettings.set('pttDelay', +e.currentTarget.value)} />
		</div>
	</div>
{/if}

<h3>Processing</h3>
<label class="check"><input type="checkbox" checked={s.noiseSuppression} onchange={(e) => setProcessing('noiseSuppression', e.currentTarget.checked)} /> <span>Noise suppression (removes keyboard, fans and background noise)</span></label>
<label class="check"><input type="checkbox" checked={s.echoCancellation} onchange={(e) => setProcessing('echoCancellation', e.currentTarget.checked)} /> <span>Echo cancellation</span></label>
<label class="check"><input type="checkbox" checked={s.autoGain} onchange={(e) => setProcessing('autoGain', e.currentTarget.checked)} /> <span>Automatic gain control</span></label>

<h3>Video</h3>
<div class="cols">
	<div class="field">
		<label for="vcam">Camera</label>
		<select id="vcam" value={s.videoDevice} onchange={(e) => setCamera(e.currentTarget.value)}>
			<option value="default">Default</option>
			{#each cameras.filter((d) => d.deviceId && d.deviceId !== 'default') as d (d.deviceId)}
				<option value={d.deviceId}>{d.label || 'Camera'}</option>
			{/each}
		</select>
	</div>
	<div class="field">
		<label for="vq">Screen share quality</label>
		<select id="vq" value={s.streamPreset} onchange={(e) => voiceSettings.set('streamPreset', e.currentTarget.value as StreamPreset)}>
			{#each Object.entries(PRESETS) as [id, p] (id)}
				<option value={id}>{p.label}</option>
			{/each}
		</select>
	</div>
</div>
<div class="cam">
	{#if preview}
		<video bind:this={previewEl} class="preview" muted autoplay playsinline></video>
	{/if}
	<button class="btn" onclick={() => (preview ? stopPreview() : startPreview())}>{preview ? 'Stop preview' : 'Preview camera'}</button>
</div>
{#if camError}<p class="error">{camError}</p>{/if}

<style>
	.cam {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 10px;
		margin-top: 4px;
	}
	.preview {
		width: 100%;
		max-width: 420px;
		aspect-ratio: 16 / 9;
		background: #111;
		border-radius: 4px;
		object-fit: cover;
		transform: scaleX(-1);
	}
	h2 {
		font-size: 22px;
		margin-bottom: 20px;
	}
	h3 {
		margin: 22px 0 8px;
		font-size: 15px;
	}
	.cols {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 0 16px;
	}
	@media (max-width: 640px) {
		.cols {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	select {
		width: 100%;
	}
	input[type='range'] {
		width: 100%;
	}
	.lbl {
		display: block;
		font-weight: 600;
		font-size: 14px;
		margin-bottom: 6px;
	}
	.test {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	.test .btn {
		flex: none;
	}
	.meter {
		position: relative;
		flex: 1;
		height: 10px;
		border: 1px solid var(--border-strong);
		border-radius: 2px;
		background: var(--bg-2);
		overflow: hidden;
	}
	.meter.big {
		height: 14px;
	}
	.lvl {
		position: absolute;
		inset: 0 auto 0 0;
		background: var(--idle);
		transition: width 60ms linear;
	}
	.lvl.over {
		background: var(--speaking);
	}
	.mark {
		position: absolute;
		top: -1px;
		bottom: -1px;
		width: 2px;
		background: var(--text);
	}
	.sens {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.radios {
		display: flex;
		gap: 20px;
		flex-wrap: wrap;
	}
	.keybind {
		min-width: 140px;
		justify-content: center;
	}
	.keybind.listening {
		border-color: var(--accent);
		color: var(--accent);
	}
	.check {
		margin: 6px 0;
	}
	.error {
		color: var(--danger);
	}
</style>
