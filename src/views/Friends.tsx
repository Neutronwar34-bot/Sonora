// Friends: add them with a code, see what they are listening to, make a
// Blend, listen together (Jam) and save the playlists they share.
import { useNavigate } from "@solidjs/router";
import { createResource, createSignal, For, onCleanup, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { type Friend, ipc } from "../ipc";
import { artistNames } from "../lib/format";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

const REFRESH_MS = 30_000;

function errorText(e: unknown, fallback: string): string {
  const detail = (e as { message?: string })?.message;
  return detail ? `${fallback} (${detail})` : fallback;
}

function FriendRow(p: { friend: Friend; onChange: () => void }) {
  const navigate = useNavigate();
  const [busy, setBusy] = createSignal(false);
  const run = async (step: () => Promise<unknown>, ok?: string) => {
    setBusy(true);
    try {
      await step();
      if (ok) showToast(ok, "success");
    } catch (e) {
      showToast(errorText(e, t("friends.failed")), "error");
    } finally {
      setBusy(false);
      p.onChange();
    }
  };
  const blend = () =>
    run(async () => {
      const id = await ipc.blendMake(p.friend.id);
      navigate(`/playlist/${id}`);
    });
  return (
    <li data-ui="friend">
      <div data-ui="friend-main">
        <span data-ui="friend-name">{p.friend.name || "—"}</span>
        <Show
          when={p.friend.status === "accepted"}
          fallback={
            <span data-ui="friend-sub">
              {t(p.friend.status === "incoming" ? "friends.incoming" : "friends.outgoing")}
            </span>
          }
        >
          <span data-ui="friend-sub">
            <Show when={p.friend.now_playing} fallback={t("friends.idle")}>
              {(n) =>
                t("friends.listening", {
                  title: n().track.title,
                  artist: artistNames(n().track),
                })
              }
            </Show>
          </span>
        </Show>
      </div>
      <div data-ui="friend-actions">
        <Show when={p.friend.status === "incoming"}>
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={busy()}
            onClick={() => void run(() => ipc.friendsAccept(p.friend.id), t("friends.accepted"))}
          >
            {t("friends.accept")}
          </Dynamic>
        </Show>
        <Show when={p.friend.status === "accepted"}>
          <Dynamic component={slot("Button")} disabled={busy()} onClick={() => void blend()}>
            {t("friends.blend")}
          </Dynamic>
        </Show>
        <Dynamic
          component={slot("Button")}
          variant="ghost"
          disabled={busy()}
          onClick={() => void run(() => ipc.friendsRemove(p.friend.id))}
        >
          {t("friends.remove")}
        </Dynamic>
      </div>
    </li>
  );
}

function Signed(p: { code: string }) {
  const [code, setCode] = createSignal("");
  const [friends, { refetch }] = createResource(() => ipc.friendsList().catch(() => []));
  const [jams, jamsCtl] = createResource(() => ipc.jamList().catch(() => []));
  const [shared, sharedCtl] = createResource(() => ipc.sharedPlaylists().catch(() => []));
  const refresh = () => {
    void refetch();
    void jamsCtl.refetch();
    void sharedCtl.refetch();
  };
  const timer = setInterval(refresh, REFRESH_MS);
  onCleanup(() => clearInterval(timer));
  const add = async () => {
    try {
      await ipc.friendsAdd(code().trim());
      setCode("");
      showToast(t("friends.requested"), "success");
      void refetch();
    } catch (e) {
      showToast(errorText(e, t("friends.badCode")), "error");
    }
  };
  const act = async (step: () => Promise<unknown>, ok?: string) => {
    try {
      await step();
      if (ok) showToast(ok, "success");
    } catch (e) {
      showToast(errorText(e, t("friends.failed")), "error");
    }
    refresh();
  };
  const joined = () => (jams() ?? []).some((j) => j.joined);
  const mine = () => (jams() ?? []).find((j) => j.mine && j.joined);
  const copy = async (text: string, ok: string) => {
    try {
      await navigator.clipboard.writeText(text);
      showToast(ok, "success");
    } catch {
      showToast(t("friends.failed"), "error");
    }
  };
  // "sonora://jam/<id>?friend=<code>": the code lets a non-friend send the
  // friend request in the same step (only friends of the host may join).
  const inviteLink = (jamId: string) =>
    `sonora://jam/${jamId}?friend=${encodeURIComponent(p.code)}`;
  const [invite, setInvite] = createSignal("");
  const joinByLink = async () => {
    const text = invite().trim();
    const id = text.match(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i)?.[0];
    const friend = text.match(/friend=([A-Za-z0-9]+)/)?.[1];
    if (!id) {
      showToast(t("jam.badLink"), "error");
      return;
    }
    try {
      await ipc.jamJoin(id);
      setInvite("");
      showToast(t("jam.joined"), "success");
    } catch {
      // Not friends yet: the request goes with the code from the link.
      if (friend && friend !== p.code) {
        try {
          await ipc.friendsAdd(friend.toUpperCase());
          showToast(t("jam.requestSent"), "success");
        } catch (e) {
          showToast(errorText(e, t("friends.failed")), "error");
        }
      } else {
        showToast(t("jam.notFriends"), "error");
      }
    }
    refresh();
  };
  return (
    <>
      <section data-ui="stats-section">
        <div data-ui="toolbar">
          <p data-ui="setting-hint">{t("friends.yourCode", { code: p.code })}</p>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            disabled={p.code === "—"}
            onClick={() => void copy(p.code, t("friends.codeCopied"))}
          >
            {t("friends.copyCode")}
          </Dynamic>
        </div>
        <div data-ui="toolbar">
          <input
            data-ui="input"
            type="text"
            spellcheck={false}
            autocomplete="off"
            aria-label={t("friends.code")}
            placeholder={t("friends.code")}
            value={code()}
            onInput={(e) => setCode(e.currentTarget.value.toUpperCase())}
          />
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={code().trim().length < 6}
            onClick={() => void add()}
          >
            {t("friends.add")}
          </Dynamic>
        </div>
      </section>

      <section data-ui="stats-section">
        <h2 data-ui="section-title">{t("friends.title")}</h2>
        <Show
          when={(friends() ?? []).length > 0}
          fallback={
            <Dynamic
              component={slot("EmptyState")}
              title={t("friends.emptyTitle")}
              message={t("friends.emptyMessage")}
            />
          }
        >
          <ul data-ui="friend-list">
            <For each={friends()}>{(f) => <FriendRow friend={f} onChange={refresh} />}</For>
          </ul>
        </Show>
      </section>

      <section data-ui="stats-section">
        <h2 data-ui="section-title">{t("jam.title")}</h2>
        <p data-ui="setting-hint">{t("jam.hint")}</p>
        <div data-ui="toolbar">
          <Show
            when={joined()}
            fallback={
              <Dynamic
                component={slot("Button")}
                onClick={() => void act(() => ipc.jamStart(), t("jam.started"))}
              >
                {t("jam.start")}
              </Dynamic>
            }
          >
            <Show when={mine()}>
              {(j) => (
                <Dynamic
                  component={slot("Button")}
                  variant="primary"
                  onClick={() =>
                    void copy(
                      t("jam.inviteText", { link: inviteLink(j().id) }),
                      t("jam.inviteCopied"),
                    )
                  }
                >
                  {t("jam.copyInvite")}
                </Dynamic>
              )}
            </Show>
            <Dynamic
              component={slot("Button")}
              variant="ghost"
              onClick={() => void act(() => ipc.jamLeave())}
            >
              {t("jam.leave")}
            </Dynamic>
          </Show>
        </div>
        <form
          data-ui="toolbar"
          onSubmit={(e) => {
            e.preventDefault();
            void joinByLink();
          }}
        >
          <input
            data-ui="input"
            type="text"
            spellcheck={false}
            autocomplete="off"
            aria-label={t("jam.joinByLink")}
            placeholder={t("jam.joinByLink")}
            value={invite()}
            onInput={(e) => setInvite(e.currentTarget.value)}
          />
          <Dynamic
            component={slot("Button")}
            disabled={!invite().trim()}
            onClick={() => void joinByLink()}
          >
            {t("jam.join")}
          </Dynamic>
        </form>
        <ul data-ui="friend-list">
          <For each={(jams() ?? []).filter((j) => !j.mine)}>
            {(j) => (
              <li data-ui="friend">
                <div data-ui="friend-main">
                  <span data-ui="friend-name">{t("jam.of", { name: j.host_name })}</span>
                  <span data-ui="friend-sub">
                    {j.track ? `${j.track.title} · ${artistNames(j.track)}` : t("jam.silent")}
                  </span>
                </div>
                <Show when={!j.joined}>
                  <Dynamic
                    component={slot("Button")}
                    onClick={() => void act(() => ipc.jamJoin(j.id), t("jam.joined"))}
                  >
                    {t("jam.join")}
                  </Dynamic>
                </Show>
              </li>
            )}
          </For>
        </ul>
      </section>

      <Show when={(shared() ?? []).length > 0}>
        <section data-ui="stats-section">
          <h2 data-ui="section-title">{t("friends.shared")}</h2>
          <ul data-ui="friend-list">
            <For each={shared()}>
              {(pl) => (
                <li data-ui="friend">
                  <div data-ui="friend-main">
                    <span data-ui="friend-name">{pl.name}</span>
                    <span data-ui="friend-sub">
                      {t("friends.sharedBy", { name: pl.owner_name, n: pl.track_count })}
                    </span>
                  </div>
                  <Show
                    when={!pl.saved}
                    fallback={<span data-ui="friend-sub">{t("friends.saved")}</span>}
                  >
                    <Dynamic
                      component={slot("Button")}
                      onClick={() =>
                        void act(() => ipc.sharedPlaylistSave(pl.id), t("friends.savedToast"))
                      }
                    >
                      {t("friends.save")}
                    </Dynamic>
                  </Show>
                </li>
              )}
            </For>
          </ul>
        </section>
      </Show>
    </>
  );
}

export default function FriendsView() {
  const navigate = useNavigate();
  const [status] = createResource(() => ipc.cloudStatus().catch(() => null));
  return (
    <section data-ui="view" data-view="friends">
      <Dynamic component={slot("PageTitle")} text={t("nav.friends")} />
      <Show
        when={!status.loading}
        fallback={<Dynamic component={slot("Loading")} label={t("common.loading")} />}
      >
        <Show
          when={status()?.signed_in}
          fallback={
            <Dynamic
              component={slot("EmptyState")}
              title={t("friends.signInTitle")}
              message={t("friends.signInMessage")}
            >
              <Dynamic component={slot("Button")} onClick={() => navigate("/settings/accounts")}>
                {t("friends.goToSettings")}
              </Dynamic>
            </Dynamic>
          }
        >
          <Signed code={status()?.profile?.friend_code ?? "—"} />
        </Show>
      </Show>
    </section>
  );
}
