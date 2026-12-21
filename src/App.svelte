<script lang="ts">
  import { onMount } from "svelte";
  import Login from "./lib/components/pages/Login.svelte";
  import Dashboard from "./lib/components/pages/Dashboard.svelte";
  import ErrorSnackbar from "./lib/components/ErrorSnackbar.svelte";
  import { getAuth, restoreSession } from "./lib/stores/auth.svelte";
  import { initializeTheme } from "./lib/stores/theme.svelte";
  import { initializeUiScale } from "./lib/stores/ui-scale.svelte";
  import { initBackButton } from "./lib/stores/back-button.svelte";
  import { t } from "./lib/stores/i18n.svelte";
  import { isAndroid } from "./lib/utils/platform";

  const auth = getAuth();

  onMount(() => {
    initializeTheme();
    initializeUiScale();
    initBackButton();
  });

  restoreSession();
</script>

<div class="app-shell">
  {#if isAndroid}
    <div class="android-safe-area android-safe-area-top" aria-hidden="true"></div>
  {/if}

  <div class="app-content">
    {#if auth.initializing}
      <div class="boot-screen">
        <p>{t("app.restoring")}</p>
      </div>
    {:else if auth.isAuthenticated}
      <Dashboard />
    {:else}
      <Login />
    {/if}
  </div>

  {#if isAndroid}
    <div class="android-safe-area android-safe-area-bottom" aria-hidden="true"></div>
  {/if}

  <ErrorSnackbar />
</div>

<style>
  .app-shell {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  .app-content {
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  .android-safe-area {
    flex-shrink: 0;
    width: 100%;
  }

  .android-safe-area-top {
    background: var(--topbar-bg);
    height: max(env(safe-area-inset-top), 24px);
  }

  .android-safe-area-bottom {
    background: var(--bg-primary);
    border-top: 1px solid var(--border);
    height: max(env(safe-area-inset-bottom), 32px);
  }

  .boot-screen {
    display: grid;
    place-items: center;
    height: 100%;
    color: var(--text-secondary);
    font-size: 0.95rem;
  }
</style>
