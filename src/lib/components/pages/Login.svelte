<script lang="ts">
  import Icon from "@iconify/svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { login, getAuth, retrySavedSession } from "../../stores/auth.svelte";
  import { t } from "../../stores/i18n.svelte";
  import { showDesktopWindowControls } from "../../utils/platform";

  const auth = getAuth();
  const appWindow = getCurrentWindow();

  let tokenInput = $state("");

  async function handleSubmit(e: Event) {
    e.preventDefault();
    if (!tokenInput.trim()) return;
    await login(tokenInput.trim());
  }

  async function handleRetrySavedSession() {
    await retrySavedSession();
  }

  async function minimizeWindow() {
    if (!showDesktopWindowControls) return;
    await appWindow.minimize();
  }

  async function toggleMaximizeWindow() {
    if (!showDesktopWindowControls) return;
    await appWindow.toggleMaximize();
  }

  async function closeWindow() {
    if (!showDesktopWindowControls) return;
    await appWindow.close();
  }
</script>

<nav class="topbar small">
  <div class="window-drag-region" data-tauri-drag-region></div>
  {#if showDesktopWindowControls}
    <div class="window-controls">
      <button class="window-btn" title={t("window.minimize")} onclick={minimizeWindow}>
        <Icon icon="mdi:window-minimize" width="1rem" />
      </button>
      <button class="window-btn" title={t("window.maximize")} onclick={toggleMaximizeWindow}>
        <Icon icon="mdi:window-maximize" width="0.875rem" />
      </button>
      <button class="window-btn window-btn-close" title={t("window.close")} onclick={closeWindow}>
        <Icon icon="mdi:close" width="1rem" />
      </button>
    </div>
  {/if}
</nav>

<div class="login-container">
  <div class="login-card">
    <h1>VRC Dashboard</h1>
    <p class="subtitle">{t("login.subtitle")}</p>

    <form onsubmit={handleSubmit}>
      <input
        type="password"
        bind:value={tokenInput}
        placeholder="authcookie_xxxxxx"
        class="token-input"
        disabled={auth.loading}
      />
      <button
        type="submit"
        class="login-btn"
        disabled={auth.loading || !tokenInput.trim()}
      >
        {auth.loading ? t("login.submitting") : t("login.submit")}
      </button>
    </form>

    {#if auth.error}
      <p class="error">{auth.error}</p>
    {/if}

    {#if auth.token}
      <button
        type="button"
        class="retry-btn"
        disabled={auth.loading}
        onclick={handleRetrySavedSession}
      >
        {t("login.retrySaved")}
      </button>
    {/if}

    <div class="instructions">
      <h3>{t("login.howToTitle")}</h3>
      <ol>
        <li>
          {t("login.step1a")} <strong>vrchat.com</strong> {t("login.step1b")} - <a
            href="https://vrchat.com/home"
            target="_blank">{t("login.link")}</a
          >
        </li>
        <li>
          {t("login.step1a")} <strong>vrchat.com/api/1/auth</strong> - <a
            href="https://vrchat.com/api/1/auth"
            target="_blank">{t("login.link")}</a
          >
        </li>
        <li>{t("login.step3a")} <code>auth</code> {t("login.step3b")}</li>
      </ol>
    </div>
  </div>
</div>

<style>
  .topbar {
    display: flex;
    align-items: center;
    height: var(--ui-control-size-lg);
    padding: 0 0.5rem;
    gap: 0.75rem;
    background: var(--topbar-bg);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }

  .topbar.small {
    height: var(--ui-control-size-lg);
  }

  .window-drag-region {
    flex: 1;
    min-width: 4rem;
    height: 100%;
  }

  .window-controls {
    display: flex;
    gap: 0.25rem;
    margin-left: 0.25rem;
  }

  .window-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: var(--ui-control-size-md);
    height: var(--ui-control-size-md);
    border-radius: 8px;
    color: var(--text-secondary);
    transition: all 0.15s;
    background: transparent;
    border: none;
  }

  .window-btn:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.03);
  }

  .window-btn-close:hover {
    color: #fff;
    background: rgba(239, 83, 80, 0.85);
  }

  .login-container {
    display: flex;
    justify-content: center;
    height: 100%;
    padding: 1rem;
    overflow-y: auto;
  }

  .login-card {
    background: var(--bg-secondary);
    border-radius: 12px;
    padding: 2rem;
    max-width: 480px;
    width: 100%;
    height: fit-content;
    margin: auto;
    box-shadow: 0 8px 32px var(--shadow);
  }

  h1 {
    font-size: 1.8rem;
    margin-bottom: 0.5rem;
    color: var(--accent);
  }

  .subtitle {
    color: var(--text-secondary);
    margin-bottom: 1.5rem;
  }

  form {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  .token-input {
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.75rem 1rem;
    min-height: var(--ui-input-min-height);
    font-size: 0.95rem;
    color: var(--text-primary);
    transition: border-color 0.2s;
  }

  .token-input:focus {
    border-color: var(--accent);
  }

  .login-btn {
    background: var(--accent);
    color: var(--on-accent);
    border-radius: 8px;
    padding: 0.75rem;
    min-height: var(--ui-input-min-height);
    font-size: 1rem;
    font-weight: 600;
    transition: background 0.2s;
  }

  .login-btn:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .login-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .retry-btn {
    width: 100%;
    margin-top: 0.75rem;
    min-height: var(--ui-input-min-height);
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text-primary);
    font-size: 0.95rem;
    font-weight: 600;
    transition: border-color 0.2s, background 0.2s;
  }

  .retry-btn:hover:not(:disabled) {
    border-color: var(--accent);
    background: rgba(255, 255, 255, 0.03);
  }

  .retry-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .error {
    color: #ef5350;
    margin-top: 0.75rem;
    font-size: 0.9rem;
  }

  .instructions {
    margin-top: 1.5rem;
    padding-top: 1.5rem;
    border-top: 1px solid var(--border);
  }

  .instructions h3 {
    font-size: 0.95rem;
    color: var(--text-secondary);
    margin-bottom: 0.75rem;
  }

  .instructions ol {
    padding-left: 1.25rem;
    color: var(--text-muted);
    font-size: 0.85rem;
    line-height: 1.8;
  }

  .instructions code {
    background: var(--bg-input);
    padding: 0.15rem 0.4rem;
    border-radius: 4px;
    font-size: 0.85rem;
  }

  @media (max-width: 480px) {
    .login-container {
      padding: 0.75rem;
    }

    .login-card {
      padding: 1.5rem;
    }
  }
</style>
