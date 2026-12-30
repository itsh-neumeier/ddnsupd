<script lang="ts">
  import { onMount } from 'svelte';
  import { api, ApiError, type Provider } from '#lib/api.ts';
  import { t, type Key } from '#lib/i18n.svelte.ts';
  let { providers }: { providers: Provider[] } = $props();
  type Client = {
    id: string;
    name: string;
    zone_name: string;
    zone_remote_id: string;
    provider_id: string;
    record_name: string;
    enabled: boolean;
    expires_at: string;
    last_used: string | null;
    last_ip: string;
    last_outcome: string;
  };
  let clients = $state<Client[]>([]);
  let busy = $state(false);
  let error = $state('');
  let credentials = $state<{ username: string; secret: string } | null>(null);
  let target = $state<Client | null>(null);
  let dialog: HTMLDialogElement;
  let formElement: HTMLFormElement;
  let editing = $state<Client | null>(null);
  let action = $state<'revoke' | 'rotate' | 'delete'>('revoke');
  const actionKey = () =>
    action === 'delete'
      ? 'dynDnsDelete'
      : action === 'rotate'
        ? 'dynDnsRotate'
        : 'dynDnsRevoke';
  function editClient(client: Client) {
    editing = client;
    credentials = null;
    error = '';
    const values = {
      name: client.name,
      provider_id: client.provider_id,
      zone_name: client.zone_name,
      zone_remote_id: client.zone_remote_id,
      record_name: client.record_name,
      expires_days: String(
        Math.max(
          1,
          Math.min(
            365,
            Math.ceil(
              (new Date(client.expires_at).getTime() - Date.now()) / 86400000
            )
          )
        )
      )
    };
    for (const [key, value] of Object.entries(values))
      (
        formElement.elements.namedItem(key) as
          HTMLInputElement | HTMLSelectElement
      ).value = value;
    formElement.scrollIntoView({ block: 'start', behavior: 'auto' });
  }
  function cancelEdit() {
    editing = null;
    formElement.reset();
  }
  function confirm(client: Client, kind: typeof action) {
    target = client;
    action = kind;
    error = '';
    dialog.showModal();
  }
  let server = $state('');
  let publicUrl = $state('');
  let settingsBusy = $state(false);
  let settingsLoaded = $state(false);
  let settingsNotice = $state('');
  type ServiceSettings = { public_url: string; effective_url: string };
  function applySettings(value: ServiceSettings) {
    publicUrl = value.public_url;
    server = new URL(value.effective_url).host;
    settingsLoaded = true;
  }
  async function loadSettings() {
    try {
      applySettings(await api<ServiceSettings>('/dyndns-settings'));
    } catch (e) {
      failure(e);
    }
  }
  async function saveSettings(event: SubmitEvent) {
    event.preventDefault();
    if (settingsBusy || !settingsLoaded) return;
    settingsBusy = true;
    settingsNotice = '';
    error = '';
    try {
      applySettings(
        await api<ServiceSettings>('/dyndns-settings', 'PUT', {
          public_url: publicUrl
        })
      );
      settingsNotice = t('saved');
    } catch (e) {
      failure(e);
    } finally {
      settingsBusy = false;
    }
  }
  onMount(() => {
    server = window.location.host;
    void loadSettings();
    void refresh();
  });
  function failure(e: unknown) {
    error = e instanceof ApiError ? t(e.code as Key) || e.code : t('failed');
  }
  async function refresh() {
    try {
      clients = (await api<{ items: Client[] }>('/api-clients')).items;
    } catch (e) {
      failure(e);
    }
  }
  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    error = '';
    credentials = null;
    const form = event.currentTarget as HTMLFormElement;
    const data = Object.fromEntries(new FormData(form));
    try {
      const payload = { ...data, expires_days: Number(data.expires_days) };
      if (editing) {
        await api(`/api-clients/${editing.id}`, 'PATCH', payload);
        cancelEdit();
      } else {
        credentials = await api('/api-clients', 'POST', payload);
        form.reset();
      }
      await refresh();
    } catch (e) {
      failure(e);
    } finally {
      busy = false;
    }
  }
  async function revoke() {
    if (!target || busy) return;
    busy = true;
    error = '';
    try {
      if (action === 'rotate')
        credentials = await api(`/api-clients/${target.id}/rotate`, 'POST');
      else {
        await api(
          `/api-clients/${target.id}${action === 'revoke' ? '/revoke' : ''}`,
          action === 'revoke' ? 'POST' : 'DELETE'
        );
        credentials = null;
      }
      if (editing?.id === target.id) cancelEdit();
      dialog.close();
      target = null;
      await refresh();
    } catch (e) {
      failure(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="card card-pad" data-testid="dyndns-service-settings">
  <h2>{t('dynDnsPublicService')}</h2>
  <p class="hint">{t('dynDnsPublicServiceHint')}</p>
  <form onsubmit={saveSettings}>
    <label class="field"
      >{t('dynDnsPublicUrl')}<input
        class="input"
        name="public_url"
        bind:value={publicUrl}
        placeholder="https://dnsupd.example.org"
        maxlength="2048"
        autocomplete="url"
        disabled={!settingsLoaded || settingsBusy}
      /></label
    >
    <button class="btn btn-primary" disabled={!settingsLoaded || settingsBusy}
      >{t('save')}</button
    >
  </form>
  {#if settingsNotice}<p role="status">{settingsNotice}</p>{/if}
</section>
<section class="card card-pad">
  <h2>{t('dynDnsClients')}</h2>
  <p class="hint">{t('dynDnsHint')}</p>
  {#if error}<div class="error" role="alert">{error}</div>{/if}
  <form onsubmit={create} bind:this={formElement}>
    {#if editing}<h3>{t('dynDnsEdit')} · {editing.name}</h3>{/if}
    <label class="field"
      >{t('name')}<input
        class="input"
        name="name"
        required
        maxlength="120"
      /></label
    >
    <label class="field"
      >{t('provider')}<select class="input" name="provider_id" required>
        {#each providers.filter((p) => p.kind === 'hetznercloud' && p.enabled) as p}<option
            value={p.id}>{p.name}</option
          >{/each}
      </select></label
    >
    <div class="field-row">
      <label class="field"
        >{t('zoneName')}<input
          class="input"
          name="zone_name"
          placeholder="neumeier.cloud"
          required
        /></label
      >
      <label class="field"
        >{t('zoneId')}<input
          class="input"
          name="zone_remote_id"
          required
          maxlength="128"
        /></label
      >
    </div>
    <label class="field"
      >{t('recordName')}<input
        class="input"
        name="record_name"
        placeholder="trmnl"
        required
      /></label
    >
    <label class="field"
      >{t('dynDnsExpiry')}<input
        class="input"
        name="expires_days"
        type="number"
        min="1"
        max="365"
        value="90"
        required
      /></label
    >
    <p class="hint">{t('dynDnsOwnership')}</p>
    <button
      class="btn btn-primary"
      disabled={busy ||
        !providers.some((p) => p.kind === 'hetznercloud' && p.enabled)}
      >{editing ? t('save') : t('dynDnsCreate')}</button
    >
    {#if editing}<button
        type="button"
        class="btn"
        disabled={busy}
        onclick={cancelEdit}>{t('cancel')}</button
      >{/if}
  </form>
  {#if credentials}
    <div class="notice" role="status">
      <p>{t('dynDnsSecretOnce')}</p>
      <label class="field"
        >{t('username')}<input
          class="input mono"
          readonly
          value={credentials.username}
        /></label
      >
      <label class="field"
        >{t('dynDnsToken')}<input
          class="input mono"
          readonly
          value={credentials.secret}
          autocomplete="off"
        /></label
      >
      <button class="btn" onclick={() => (credentials = null)}
        >{t('close')}</button
      >
    </div>
  {/if}
  <h3>{t('dynDnsUnifi')}</h3>
  <p class="hint">{t('dynDnsUnifiHint')}</p>
  <label class="field"
    >{t('dynDnsBuiltinServer')}<input
      class="input mono"
      readonly
      value={server}
    /></label
  >
  <label class="field"
    >{t('dynDnsServer')}<input
      class="input mono"
      readonly
      value={`${server}/nic/update?hostname=%h&myip=%i`}
    /></label
  >
  <p class="hint">{t('dynDnsProfile')}</p>
  <p class="hint">{t('dynDnsTls')}</p>
  {#each clients as client}
    <div class="provider-row router-client">
      <div>
        <strong>{client.name}</strong>
        <p class="hint mono">{t('username')}: {client.id}</p>
        <p class="hint">
          {providers.find((provider) => provider.id === client.provider_id)
            ?.name ?? ''}
        </p>
        <p class="hint">
          {client.record_name === '@'
            ? client.zone_name
            : `${client.record_name}.${client.zone_name}`} · A / AAAA
        </p>
        <p class="hint">
          {t('dynDnsValidUntil')}: {new Date(
            client.expires_at
          ).toLocaleDateString()}
        </p>
      </div>
      <p class="hint">
        {t('dynDnsLatest')}: {client.last_used
          ? new Date(client.last_used).toLocaleString()
          : '—'} · {client.last_ip || '—'} · {client.last_outcome === 'verified'
          ? t('no_change')
          : client.last_outcome === 'failed'
            ? t('failed')
            : t('unknown')}
      </p>
      <div class="router-actions">
        <button class="btn" disabled={busy} onclick={() => editClient(client)}
          >{t('dynDnsEdit')}</button
        >
        <button
          class="btn"
          disabled={busy}
          onclick={() => confirm(client, 'rotate')}>{t('dynDnsRotate')}</button
        >
        <button
          class="btn"
          disabled={busy || !client.enabled}
          onclick={() => confirm(client, 'revoke')}
          >{client.enabled ? t('dynDnsRevoke') : t('dynDnsRevoked')}</button
        >
        <button
          class="btn"
          disabled={busy}
          onclick={() => confirm(client, 'delete')}>{t('dynDnsDelete')}</button
        >
      </div>
    </div>
  {/each}
</section>
<dialog
  bind:this={dialog}
  oncancel={(event) => {
    if (busy) event.preventDefault();
  }}
>
  <h2>{t(actionKey())}</h2>
  {#if error}<div class="error" role="alert">{error}</div>{/if}
  <p><strong>{target?.name}</strong></p>
  <p class="hint">
    {t(
      action === 'delete'
        ? 'dynDnsDeleteHint'
        : action === 'rotate'
          ? 'dynDnsRotateHint'
          : 'dynDnsRevokeHint'
    )}
  </p>
  <div class="dialog-actions">
    <button class="btn" disabled={busy} onclick={() => dialog.close()}
      >{t('cancel')}</button
    ><button class="btn btn-primary" disabled={busy} onclick={revoke}
      >{t(actionKey())}</button
    >
  </div>
</dialog>

<style>
  .router-client {
    flex-wrap: wrap;
  }
  .router-client > div {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .router-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
</style>
