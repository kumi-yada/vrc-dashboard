<script lang="ts">
  import Icon from "@iconify/svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import type { InstanceGroup, Notification, UserProfile, WorldData } from "../types";
  import {
    clearAllNotifications,
    deleteNotification,
    fetchNotifications,
    fetchInstance,
    fetchFullUserProfile,
    fetchWorld,
    getPipelineAuthToken,
    logout,
    getAuth,
  } from "../stores/auth.svelte";
  import { resolveOwnerName } from "../stores/friends.svelte";
  import { getI18n, t } from "../stores/i18n.svelte";
  import { registerBackHandler } from "../stores/back-button.svelte";
  import { isAndroid, showDesktopWindowControls } from "../utils/platform";
  import { parseInstanceId } from "../utils/instance";
  import UserMenuDialog from "./UserMenuDialog.svelte";
  import UserAvatar from "./UserAvatar.svelte";
  import UtilityDialog from "./UtilityDialog.svelte";
  import WorldDialog from "./WorldDialog.svelte";

  interface Props {
    activeTab: string;
    onTabChange: (tab: string) => void;
  }

  const NOTIFICATION_REFRESH_COOLDOWN_MS = 10_000;
  const NOTIFICATION_PIPELINE_URL = "wss://pipeline.vrchat.cloud/";

  let { activeTab, onTabChange }: Props = $props();

  const auth = getAuth();
  const i18n = getI18n();
  const appWindow = getCurrentWindow();
  let showUserMenu = $state(false);
  let showNotifications = $state(false);
  let showUtility = $state(false);
  let notifications = $state.raw<Notification[]>([]);
  let notificationsLoading = $state(false);
  let notificationsError = $state<string | null>(null);
  let refetchingNotifications = $state(false);
  let clearingNotifications = $state(false);
  let deletingNotifications = $state.raw<Record<string, boolean>>({});
  let notificationsWrapperEl = $state<HTMLElement | null>(null);
  let notificationsPopupEl = $state<HTMLElement | null>(null);
  let userMenuWrapperEl = $state<HTMLElement | null>(null);
  let utilityWrapperEl = $state<HTMLElement | null>(null);
  let topbarEl = $state<HTMLElement | null>(null);
  let notificationUserDialogOpen = $state(false);
  let notificationUser = $state<UserProfile | null>(null);
  let notificationUserLoading = $state(false);
  let notificationUserError = $state<string | null>(null);
  let notificationWorldDialogOpen = $state(false);
  let notificationWorld = $state<WorldData | null>(null);
  let notificationGroup = $state<InstanceGroup | null>(null);
  let notificationWorldLoading = $state(false);
  let notificationWorldError = $state<string | null>(null);
  let lastNotificationRefreshTime = 0;
  let notificationSocket: WebSocket | null = null;
  let notificationReconnectTimer: ReturnType<typeof setTimeout> | null = null;
  let notificationPipelineRequest = 0;
  let notificationCount = $derived(notifications.length);
  let notificationBadgeLabel = $derived(notificationCount > 99 ? "99+" : String(notificationCount));

  const tabs = [
    { id: "friends", labelKey: "tab.friends", icon: "mdi:account-group" },
    { id: "worlds", labelKey: "tab.worlds", icon: "mdi:earth" },
    { id: "recent", labelKey: "tab.recent", icon: "mdi:history" },
    { id: "avatars", labelKey: "tab.avatars", icon: "mdi:human" },
    { id: "instances", labelKey: "tab.instances", icon: "mdi:bookmark" },
  ] as const;

  async function handleLogout() {
    showUserMenu = false;
    showNotifications = false;
    showUtility = false;
    await logout();
  }

  function getNotificationFallbackMessage(type: string): string {
    switch (type) {
      case "friendRequest":
        return t("notif.fallback.friendRequest");
      case "invite":
      case "invite.instance.contentGated":
        return t("notif.fallback.invite");
      case "group.invite":
        return t("notif.fallback.groupInvite");
      default:
        return t("notif.fallback.default");
    }
  }

  function getNotificationMessage(notification: Notification): string {
    const message = notification.message.trim();
    const title = notification.title?.trim() ?? "";
    return message || title || getNotificationFallbackMessage(notification.type);
  }

  function formatNotificationDate(createdAt: string): string {
    const date = new Date(createdAt);
    if (Number.isNaN(date.getTime())) {
      return createdAt;
    }

    return new Intl.DateTimeFormat(i18n.tag, {
      dateStyle: "short",
      timeStyle: "short",
    }).format(date);
  }

  function parseNotificationValue(value: unknown): unknown {
    if (typeof value !== "string") {
      return value;
    }

    const text = value.trim();
    if (!text) {
      return "";
    }

    try {
      return JSON.parse(text);
    } catch {
      return text;
    }
  }

  function stringifyNotificationValue(value: unknown): string {
    if (value === null || value === undefined) {
      return "";
    }

    if (typeof value === "string") {
      const text = value.trim();
      if (!text || text === "{}") {
        return "";
      }

      const parsed = parseNotificationValue(text);
      return parsed === text ? text : stringifyNotificationValue(parsed) || text;
    }

    if (typeof value !== "object" || Array.isArray(value)) {
      return String(value);
    }

    return Object.entries(value as Record<string, unknown>)
      .map(([key, entryValue]) => `${key}: ${typeof entryValue === "string" ? entryValue : JSON.stringify(entryValue)}`)
      .filter((entry) => entry.length > 0)
      .join(" | ");
  }

  function getNotificationField(value: unknown, fieldNames: string[]): string {
    const parsed = parseNotificationValue(value);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return "";
    }

    const record = parsed as Record<string, unknown>;
    for (const fieldName of fieldNames) {
      const fieldValue = record[fieldName];
      if (typeof fieldValue === "string" && fieldValue.trim()) {
        return fieldValue.trim();
      }
    }

    for (const fieldValue of Object.values(record)) {
      const nestedValue = getNotificationField(fieldValue, fieldNames);
      if (nestedValue) {
        return nestedValue;
      }
    }

    return "";
  }

  function getNotificationStringField(notification: Notification, fieldNames: string[]): string {
    return getNotificationField(notification, fieldNames) ||
      getNotificationField(notification.details, fieldNames) ||
      getNotificationField(notification.data, fieldNames);
  }

  function getInviteLocation(notification: Notification): string {
    const location = getNotificationStringField(notification, ["location", "instanceLocation"]);
    if (location.startsWith("wrld_")) {
      return location;
    }

    const worldId = getNotificationStringField(notification, ["worldId", "world_id"]);
    const instanceId = getNotificationStringField(notification, ["instanceId", "instance_id"]);
    if (instanceId.startsWith("wrld_")) {
      return instanceId;
    }
    if (worldId && instanceId) {
      return `${worldId}:${instanceId}`;
    }

    const rawText = [notification.message, notification.title, notification.details, notification.data]
      .map(stringifyNotificationValue)
      .join(" ");
    return rawText.match(/wrld_[^:\s"'}|,]+:[^\s"'}|,]+/)?.[0] ?? "";
  }

  function getNotificationCreatedAt(notification: Notification): string {
    return notification.createdAt ?? notification.created_at ?? "";
  }

  function getNotificationSender(notification: Notification): string {
    return notification.senderUsername?.trim() || notification.title?.trim() || "VRChat";
  }

  function canOpenNotificationInstance(notification: Notification): boolean {
    return notification.type.startsWith("invite") && Boolean(getInviteLocation(notification));
  }

  function canOpenNotificationUser(notification: Notification): boolean {
    return notification.type === "friendRequest" && Boolean(notification.senderUserId);
  }

  function closeNotificationUserDialog(): void {
    notificationUserDialogOpen = false;
    notificationUserLoading = false;
    notificationUserError = null;
    notificationUser = null;
  }

  function closeNotificationWorldDialog(): void {
    notificationWorldDialogOpen = false;
    notificationWorldLoading = false;
    notificationWorldError = null;
    notificationWorld = null;
    notificationGroup = null;
  }

  async function handleOpenNotificationUser(notification: Notification): Promise<void> {
    if (!notification.senderUserId) {
      return;
    }

    showNotifications = false;
    notificationUserDialogOpen = true;
    notificationUser = null;
    notificationUserLoading = true;
    notificationUserError = null;

    try {
      notificationUser = await fetchFullUserProfile(notification.senderUserId);
    } catch (error) {
      notificationUserError = error instanceof Error ? error.message : String(error);
    } finally {
      notificationUserLoading = false;
    }
  }

  async function handleOpenNotificationInstance(notification: Notification): Promise<void> {
    const location = getInviteLocation(notification);
    await openNotificationLocation(location);
  }

  async function handleOpenNotificationGroup(group: InstanceGroup): Promise<void> {
    await openNotificationLocation(group.location);
  }

  function getInstanceOwnerId(instance: Awaited<ReturnType<typeof fetchInstance>> | null): string {
    return instance?.ownerId ?? instance?.private ?? instance?.hidden ?? instance?.friends ?? instance?.creatorId ?? "";
  }

  async function openNotificationLocation(location: string): Promise<void> {
    const parsed = parseInstanceId(location);
    if (!parsed) {
      return;
    }

    showNotifications = false;
    notificationWorldDialogOpen = true;
    notificationWorld = null;
    notificationWorldError = null;
    notificationWorldLoading = true;

    const fallbackGroup: InstanceGroup = {
      location,
      parsed,
      instance: null,
      ownerName: "",
      friends: [],
    };
    notificationGroup = fallbackGroup;

    try {
      const [instanceResult, worldResult] = await Promise.allSettled([
        fetchInstance(location),
        fetchWorld(parsed.worldId),
      ]);
      const instance = instanceResult.status === "fulfilled" ? instanceResult.value : null;
      const world = worldResult.status === "fulfilled" ? worldResult.value : instance?.world ?? null;
      const ownerId = getInstanceOwnerId(instance) || parsed.ownerId;
      const ownerName = ownerId ? await resolveOwnerName(ownerId) : "";

      notificationWorld = world;
      notificationGroup = {
        ...fallbackGroup,
        instance,
        ownerName,
      };

      if (!world) {
        notificationWorldError = t("notif.error.loadWorld");
      }
    } catch (error) {
      notificationWorldError = error instanceof Error ? error.message : String(error);
    } finally {
      notificationWorldLoading = false;
    }
  }

  function isDeletingNotification(notificationId: string): boolean {
    return deletingNotifications[notificationId] === true;
  }

  function parsePipelinePayload(value: unknown): unknown {
    if (typeof value !== "string") {
      return value;
    }

    try {
      return JSON.parse(value);
    } catch {
      return value;
    }
  }

  function getPipelineNotification(value: unknown): Notification | null {
    const parsed = parsePipelinePayload(value);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return null;
    }

    const payload = parsed as Record<string, unknown>;
    const content = parsePipelinePayload(payload.content);
    if (content && typeof content === "object" && !Array.isArray(content)) {
      return getPipelineNotification(content);
    }

    const notification = parsePipelinePayload(payload.notification);
    if (notification && typeof notification === "object" && !Array.isArray(notification)) {
      return getPipelineNotification(notification);
    }

    if (typeof payload.id === "string" && typeof payload.type === "string") {
      return payload as unknown as Notification;
    }

    return null;
  }

  function isNotificationPipelineEvent(value: unknown): boolean {
    const parsed = parsePipelinePayload(value);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return false;
    }

    const payload = parsed as Record<string, unknown>;
    const type = typeof payload.type === "string" ? payload.type.toLowerCase() : "";
    if (
      type.includes("notification") ||
      type.includes("invite") ||
      (type.includes("friend") && type.includes("request"))
    ) {
      return true;
    }

    return isNotificationPipelineEvent(payload.content);
  }

  function upsertNotification(notification: Notification): void {
    if (!notification.id) {
      return;
    }

    notifications = [
      notification,
      ...notifications.filter((existing) => existing.id !== notification.id),
    ];
  }

  function disconnectNotificationPipeline(): void {
    notificationPipelineRequest += 1;

    if (notificationReconnectTimer) {
      clearTimeout(notificationReconnectTimer);
      notificationReconnectTimer = null;
    }

    if (notificationSocket) {
      notificationSocket.onopen = null;
      notificationSocket.onmessage = null;
      notificationSocket.onerror = null;
      notificationSocket.onclose = null;
      notificationSocket.close();
      notificationSocket = null;
    }
  }

  async function connectNotificationPipeline(requestId: number): Promise<void> {
    try {
      const authToken = await getPipelineAuthToken();
      if (requestId !== notificationPipelineRequest || !auth.user) {
        return;
      }

      const url = `${NOTIFICATION_PIPELINE_URL}?authToken=${encodeURIComponent(authToken)}`;
      const socket = new WebSocket(url);
      notificationSocket = socket;

      socket.onmessage = (event) => {
        const payload = parsePipelinePayload(event.data);
        const notification = getPipelineNotification(payload);
        if (notification) {
          upsertNotification(notification);
        }

        if (isNotificationPipelineEvent(payload)) {
          void loadNotifications(true);
        }
      };

      socket.onclose = () => {
        if (requestId !== notificationPipelineRequest || !auth.user) {
          return;
        }

        notificationReconnectTimer = setTimeout(() => {
          void connectNotificationPipeline(requestId);
        }, 15_000);
      };
    } catch {
      if (requestId === notificationPipelineRequest && auth.user) {
        notificationReconnectTimer = setTimeout(() => {
          void connectNotificationPipeline(requestId);
        }, 15_000);
      }
    }
  }

  async function loadNotifications(manual = false): Promise<void> {
    if (notificationsLoading || refetchingNotifications) {
      return;
    }

    if (manual) {
      refetchingNotifications = true;
    } else {
      notificationsLoading = true;
    }

    notificationsError = null;

    try {
      notifications = await fetchNotifications({
        notificationType: "all",
        sent: false,
        hidden: false,
        offset: 0,
        n: 40,
      });
    } catch (e) {
      notificationsError = e instanceof Error ? e.message : String(e);
    } finally {
      if (manual) {
        refetchingNotifications = false;
      } else {
        notificationsLoading = false;
      }
    }
  }

  async function handleToggleNotifications(): Promise<void> {
    showNotifications = !showNotifications;
    showUserMenu = false;
    showUtility = false;

    if (showNotifications) {
      await loadNotifications();
    }
  }

  function handleToggleUserMenu(): void {
    showUserMenu = !showUserMenu;
    if (showUserMenu) {
      showNotifications = false;
      showUtility = false;
    }
  }

  function handleToggleUtility(): void {
    showUtility = !showUtility;
    if (showUtility) {
      showNotifications = false;
      showUserMenu = false;
    }
  }

  async function handleRefetchNotifications(): Promise<void> {
    await loadNotifications(true);
  }

  function handleWindowFocus(): void {
    const now = Date.now();
    if (now - lastNotificationRefreshTime < NOTIFICATION_REFRESH_COOLDOWN_MS) {
      return;
    }

    lastNotificationRefreshTime = now;
    void loadNotifications(true);
  }

  async function handleDeleteNotification(notificationId: string): Promise<void> {
    if (isDeletingNotification(notificationId) || clearingNotifications) {
      return;
    }

    deletingNotifications = {
      ...deletingNotifications,
      [notificationId]: true,
    };

    notificationsError = null;

    try {
      await deleteNotification(notificationId);
      notifications = notifications.filter((notification) => notification.id !== notificationId);
    } catch (e) {
      notificationsError = e instanceof Error ? e.message : String(e);
    } finally {
      const next = { ...deletingNotifications };
      delete next[notificationId];
      deletingNotifications = next;
    }
  }

  async function handleClearAllNotifications(): Promise<void> {
    if (clearingNotifications || notificationsLoading || notifications.length === 0) {
      return;
    }

    clearingNotifications = true;
    notificationsError = null;

    try {
      await clearAllNotifications();
      notifications = [];
    } catch (e) {
      notificationsError = e instanceof Error ? e.message : String(e);
    } finally {
      clearingNotifications = false;
    }
  }

  function handleDocumentClick(event: MouseEvent): void {
    const target = event.target;
    if (!(target instanceof Node)) {
      return;
    }

    if (
      notificationsWrapperEl?.contains(target) ||
      notificationsPopupEl?.contains(target) ||
      userMenuWrapperEl?.contains(target) ||
      utilityWrapperEl?.contains(target)
    ) {
      return;
    }

    showNotifications = false;
    showUserMenu = false;
    showUtility = false;
  }

  async function minimizeWindow() {
    if (!showDesktopWindowControls) return;
    await appWindow.minimize();
  }

  async function toggleMaximizeWindow() {
    if (!showDesktopWindowControls) return;
    await appWindow.toggleMaximize();
    resetTopbarScroll();
  }

  async function closeWindow() {
    if (!showDesktopWindowControls) return;
    await appWindow.close();
  }

  function resetTopbarScroll(): void {
    requestAnimationFrame(() => {
      if (topbarEl) {
        topbarEl.scrollLeft = 0;
      }
    });
  }

  $effect(() => {
    if (!auth.user) {
      disconnectNotificationPipeline();
      return;
    }

    const requestId = notificationPipelineRequest + 1;
    notificationPipelineRequest = requestId;
    void connectNotificationPipeline(requestId);

    return disconnectNotificationPipeline;
  });

  $effect(() => {
    if (!isAndroid || (!showNotifications && !showUserMenu)) return;
    return registerBackHandler(() => {
      showNotifications = false;
      showUserMenu = false;
      return true;
    });
  });
</script>

<svelte:document onclick={handleDocumentClick} />
<svelte:window onresize={resetTopbarScroll} onfocus={handleWindowFocus} />

<nav class="topbar" bind:this={topbarEl}>
  <div class="tabs">
    {#each tabs as tab (tab.id)}
      <button
        class="tab"
        class:active={activeTab === tab.id}
        onclick={() => onTabChange(tab.id)}
      >
        <Icon icon={tab.icon} width="1.125rem" />
        <span class="tab-label">{t(tab.labelKey)}</span>
      </button>
    {/each}
  </div>

  <div class="window-drag-region" data-tauri-drag-region></div>

  <div class="actions">
    <div class="utility-wrapper" bind:this={utilityWrapperEl}>
      <button
        class="icon-btn"
        class:active={showUtility}
        title={t("topbar.utilities")}
        onclick={handleToggleUtility}
      >
        <Icon icon="mdi:tools" width="1.375rem" />
      </button>

      {#if showUtility}
        <UtilityDialog onClose={() => (showUtility = false)} />
      {/if}
    </div>
    <div class="notifications-wrapper" bind:this={notificationsWrapperEl}>
      <button
        class="icon-btn notification-btn"
        class:active={showNotifications}
        title={notificationCount > 0 ? t("notif.count", { count: notificationCount }) : t("notif.title")}
        onclick={() => void handleToggleNotifications()}
      >
        <Icon icon="mdi:bell-outline" width="1.375rem" />
        {#if notificationCount > 0}
          <span class="notification-badge" aria-label={t("notif.count", { count: notificationCount })}>
            {notificationBadgeLabel}
          </span>
        {/if}
      </button>
    </div>
    {#if auth.user}
      <div class="user-menu-wrapper" bind:this={userMenuWrapperEl}>
        <button
          class="avatar-btn"
          class:active={showUserMenu}
          type="button"
          title={auth.user.displayName}
          onclick={handleToggleUserMenu}
        >
          <UserAvatar friend={auth.user} size={32} />
        </button>

        {#if showUserMenu}
          <UserMenuDialog
            user={auth.user}
            onClose={() => (showUserMenu = false)}
            onLogout={handleLogout}
          />
        {/if}
      </div>
    {/if}

    {#if showDesktopWindowControls}
      <div class="window-controls">
        <button class="window-btn" title={t("window.minimize")} onclick={minimizeWindow}>
          <Icon icon="mdi:window-minimize" width="1rem" />
        </button>
        <button
          class="window-btn"
          title={t("window.maximize")}
          onclick={toggleMaximizeWindow}
        >
          <Icon icon="mdi:window-maximize" width="0.875rem" />
        </button>
        <button
          class="window-btn window-btn-close"
          title={t("window.close")}
          onclick={closeWindow}
        >
          <Icon icon="mdi:close" width="1rem" />
        </button>
      </div>
    {/if}
  </div>
</nav>

{#if showNotifications}
  <div class="notifications-popup" bind:this={notificationsPopupEl}>
    <div class="popup-card notifications-card">
      <div class="notifications-header">
        <h3>{t("notif.title")}</h3>
        <div class="notifications-header-actions">
          <button
            class="popup-action-btn"
            type="button"
            disabled={notificationsLoading || refetchingNotifications || clearingNotifications}
            onclick={() => void handleRefetchNotifications()}
          >
            {refetchingNotifications ? t("notif.refreshing") : t("notif.refetch")}
          </button>
          <button
            class="popup-action-btn danger"
            type="button"
            disabled={notificationsLoading || clearingNotifications || notifications.length === 0}
            onclick={() => void handleClearAllNotifications()}
          >
            {clearingNotifications ? t("notif.clearing") : t("notif.clearAll")}
          </button>
        </div>
      </div>

      {#if notificationsLoading}
        <div class="notifications-state">{t("notif.loading")}</div>
      {:else if notificationsError}
        <div class="notifications-state notifications-state-error">
          {notificationsError}
        </div>
      {:else if notifications.length === 0}
        <div class="notifications-state">{t("notif.empty")}</div>
      {:else}
        <div class="notification-list">
          {#each notifications as notification (notification.id)}
            <article class="notification-row">
              <div class="notification-main">
                <div class="notification-topline">
                  <span class="notification-sender">{getNotificationSender(notification)}</span>
                  <span class="notification-time">
                    {formatNotificationDate(getNotificationCreatedAt(notification))}
                  </span>
                </div>
                <p class="notification-message">
                  {getNotificationMessage(notification)}
                </p>
                {#if canOpenNotificationInstance(notification) || canOpenNotificationUser(notification)}
                  <div class="notification-actions">
                    {#if canOpenNotificationInstance(notification)}
                      <button
                        class="notification-link-btn"
                        type="button"
                        onclick={() => void handleOpenNotificationInstance(notification)}
                      >
                        {t("notif.openInstance")}
                      </button>
                    {/if}
                    {#if canOpenNotificationUser(notification)}
                      <button
                        class="notification-link-btn"
                        type="button"
                        onclick={() => void handleOpenNotificationUser(notification)}
                      >
                        {t("notif.openUser")}
                      </button>
                    {/if}
                  </div>
                {/if}
              </div>
              <button
                class="notification-delete-btn"
                type="button"
                disabled={isDeletingNotification(notification.id) || clearingNotifications}
                onclick={() => void handleDeleteNotification(notification.id)}
              >
                {isDeletingNotification(notification.id) ? t("notif.deleting") : t("notif.delete")}
              </button>
            </article>
          {/each}
        </div>
      {/if}
    </div>
  </div>
{/if}

{#if notificationUserDialogOpen}
  <UserMenuDialog
    user={notificationUser}
    loading={notificationUserLoading}
    error={notificationUserError}
    onClose={closeNotificationUserDialog}
  />
{/if}

{#if notificationWorldDialogOpen}
  <WorldDialog
    world={notificationWorld}
    group={notificationGroup}
    loading={notificationWorldLoading}
    error={notificationWorldError}
    onClose={closeNotificationWorldDialog}
    onOpenInstance={handleOpenNotificationGroup}
  />
{/if}

<style>
  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    min-width: 0;
    overflow-x: auto;
    overflow-y: visible;
    scrollbar-width: thin;
    background: var(--topbar-bg);
    padding: 0 1rem;
    flex-shrink: 0;
    border-bottom: 1px solid var(--border);
  }

  .topbar::-webkit-scrollbar {
    height: 4px;
  }

  .topbar::-webkit-scrollbar-thumb {
    background: rgba(255, 255, 255, 0.18);
    border-radius: 999px;
  }

  .tabs {
    display: flex;
    flex: 0 0 auto;
    gap: 0;
    min-width: 0;
  }

  .window-drag-region {
    flex: 1 0 1rem;
    min-width: 1rem;
    height: 100%;
  }

  .tab {
    display: flex;
    flex: 0 0 auto;
    align-items: center;
    gap: 0.4rem;
    padding: 0.5rem 0.625rem;
    border-radius: 6px;
    font-size: 0.9rem;
    white-space: nowrap;
    color: var(--text-secondary);
    transition: all 0.15s;
  }

  .tab:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.05);
  }

  .tab.active {
    color: var(--text-primary);
    background: rgba(var(--accent-rgb), 0.15);
  }

  @media (max-width: 560px) {
    .tabs {
      gap: 0;
    }

    .tab {
      padding: 0.35rem;
    }

    .tab-label {
      display: none;
    }
  }

  .actions {
    display: flex;
    flex: 0 0 auto;
    gap: 0.5rem;
    align-items: center;
  }

  .window-controls {
    display: flex;
    gap: 0.25rem;
    margin-left: 0.25rem;
  }

  .icon-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: var(--ui-control-size-lg);
    height: var(--ui-control-size-lg);
    border-radius: 8px;
    color: var(--text-secondary);
    transition: all 0.15s;
  }

  .icon-btn:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.05);
  }

  .icon-btn.active {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.06);
  }

  .notification-btn {
    position: relative;
  }

  .notification-badge {
    position: absolute;
    right: 0.1rem;
    bottom: 0.05rem;
    min-width: 1rem;
    height: 1rem;
    padding: 0 0.22rem;
    border: 1px solid var(--bg-primary);
    border-radius: 999px;
    background: #ef5350;
    color: #fff;
    font-size: 0.62rem;
    font-weight: 700;
    line-height: 0.95rem;
    text-align: center;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.35);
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
  }

  .window-btn:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.05);
  }

  .window-btn-close:hover {
    color: #fff;
    background: rgba(239, 83, 80, 0.85);
  }

  .user-menu-wrapper {
    display: flex;
    justify-content: center;
    align-items: center;
  }

  .avatar-btn :global(.user-avatar) {
    border-radius: 10px;
    display: block;
  }

  .notifications-wrapper {
    position: relative;
    display: flex;
    align-items: center;
  }

  .utility-wrapper {
    position: relative;
    display: flex;
    align-items: center;
  }

  .notifications-popup {
    position: fixed;
    right: 1rem;
    top: calc(3.25rem + env(safe-area-inset-top, 0px));
    z-index: 120;
  }

  .popup-card {
    background: var(--bg-primary);
    color: var(--text-primary);
    border: 1px solid var(--border);
    padding: 0.6rem 0.75rem;
    border-radius: 8px;
    min-width: var(--ui-popup-min-width);
    box-shadow: 0 6px 18px rgba(0,0,0,0.35);
    font-size: 0.9rem;
  }

  .notifications-card {
    width: min(var(--ui-notifications-width), calc(100vw - 2rem));
    min-width: var(--ui-popup-wide-min-width);
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }

  .notifications-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.5rem;
  }

  .notifications-header h3 {
    margin: 0;
    font-size: 0.95rem;
    font-weight: 600;
  }

  .notifications-header-actions {
    display: flex;
    gap: 0.35rem;
  }

  .popup-action-btn {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 0.28rem 0.52rem;
    font-size: 0.78rem;
    color: var(--text-secondary);
    transition: all 0.15s;
  }

  .popup-action-btn:hover:enabled {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.05);
  }

  .popup-action-btn:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .popup-action-btn.danger:hover:enabled {
    color: #fff;
    border-color: rgba(239, 83, 80, 0.6);
    background: rgba(239, 83, 80, 0.5);
  }

  .notifications-state {
    border: 1px dashed var(--border);
    border-radius: 8px;
    padding: 0.65rem 0.75rem;
    color: var(--text-secondary);
    text-align: center;
  }

  .notifications-state-error {
    border-style: solid;
    border-color: rgba(239, 83, 80, 0.5);
    color: #ff9f9f;
  }

  .notification-list {
    display: flex;
    flex-direction: column;
    max-height: 22rem;
    overflow-y: auto;
    margin-right: -0.25rem;
    padding-right: 0.25rem;
  }

  .notification-row {
    display: flex;
    gap: 0.65rem;
    padding: 0.6rem 0;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }

  .notification-row:first-child {
    border-top: none;
    padding-top: 0.2rem;
  }

  .notification-main {
    min-width: 0;
    flex: 1;
  }

  .notification-topline {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    justify-content: space-between;
  }

  .notification-sender {
    font-weight: 600;
    color: var(--text-primary);
  }

  .notification-time {
    color: var(--text-secondary);
    font-size: 0.73rem;
    white-space: nowrap;
  }

  .notification-message {
    margin: 0.22rem 0 0;
  }

  .notification-message {
    color: var(--text-primary);
    line-height: 1.3;
  }

  .notification-delete-btn {
    align-self: flex-start;
    border: 1px solid var(--border);
    border-radius: 6px;
    color: var(--text-secondary);
    padding: 0.2rem 0.45rem;
    font-size: 0.74rem;
    transition: all 0.15s;
    white-space: nowrap;
  }

  .notification-delete-btn:hover:enabled {
    color: #fff;
    border-color: rgba(239, 83, 80, 0.65);
    background: rgba(239, 83, 80, 0.5);
  }

  .notification-delete-btn:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .notification-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    margin-top: 0.45rem;
  }

  .notification-link-btn {
    border: 1px solid rgba(var(--accent-rgb), 0.45);
    border-radius: 6px;
    color: var(--accent);
    padding: 0.2rem 0.45rem;
    font-size: 0.74rem;
    transition: all 0.15s;
  }

  .notification-link-btn:hover {
    color: var(--text-primary);
    background: rgba(var(--accent-rgb), 0.14);
  }
</style>
