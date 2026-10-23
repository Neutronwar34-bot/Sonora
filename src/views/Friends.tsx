// Friends: what they're listening to (cards with the cover, like Spotify's
// friend activity), requests, listening together (Jam), your code to add
// friends, Blend, and the playlists they share.
import { useNavigate } from "@solidjs/router";
import { createResource, createSignal, For, onCleanup, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { playTracks } from "../hooks/trackActions";
import { t } from "../i18n";
import { type Friend, ipc, type JamView, type Track } from "../ipc";
import { artistNames } from "../lib/format";
import { openContextMenu, showToast } from "../stores/ui";
import { slot } from "../themes/registry";

const REFRESH_MS = 30_000;

function errorText(e: unknown, fallback: string): string {
  const detail = (e as { message?: string })?.message;
  return detail ? `${fallback} (${detail})` : fallback;
}

/** A colour of its own for each friend's initial. */
function hue(text: string): number {
  let h = 0;
  for (const c of text) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
}

function Avatar(p: { name: string }) {
  const name = () => p.name || "?";
  return (
    <span
      data-ui="friend-avatar"
      style={{ "--avatar-hue": String(hue(name())) }}
      aria-hidden="true"
    >
      {name().slice(0, 1).toUpperCase()}
    </span>
  );
}

function FriendCard(p: { friend: Friend; jam?: JamView; onChange: () => void }) {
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
  const more = (e: MouseEvent) =>
    openContextMenu(e, [
      ...(p.friend.status === "accepted"
        ? [{ id: "blend", label: t("friends.blend"), run: () => void blend() }]
        : []),
      {
        id: "remove",
        label: p.friend.status === "incoming" ? t("friends.decline") : t("friends.remove"),
        danger: true,
        run: () => void run(() => ipc.friendsRemove(p.friend.id)),
      },
    ]);
  return (
    <li
      data-ui="friend-card"
      data-status={p.friend.status}
      data-live={p.friend.now_playing ? "" : undefined}
    >
      <div data-ui="friend-head">
        <Avatar name={p.friend.name} />
        <div data-ui="friend-main">
          <span data-ui="friend-name">{p.friend.name || "—"}</span>
          <span data-ui="friend-sub">
            <Show
              when={p.friend.status === "accepted"}
              fallback={t(p.friend.status === "incoming" ? "friends.incoming" : "friends.outgoing")}
            >
              {p.friend.now_playing ? t("friends.listeningNow") : t("friends.idle")}
            </Show>
          </span>
        </div>
        <button
          type="button"
          data-ui="icon-button"
          aria-label={t("common.more")}
          disabled={busy()}
          onClick={more}
        >
          …
        </button>
      </div>
      <Show when={p.friend.status === "accepted" ? p.friend.now_playing : null}>
        {(n) => (
          <button
            type="button"
            data-ui="friend-track"
            title={t("friends.playThis")}
            onClick={() => void playTracks({ kind: "tracks" }, [n().track], 0)}
          >
            <Dynamic
              component={slot("CoverArt")}
              url={n().track.thumbnail?.url ?? null}
              alt=""
              size={56}
            />
            <span data-ui="friend-track-text">
              <span data-ui="track-title">{n().track.title}</span>
              <span data-ui="track-artists">{artistNames(n().track)}</span>
            </span>
            <span data-ui="friend-eq" aria-hidden="true">
              <i />
              <i />
              <i />
            </span>
          </button>
        )}
      </Show>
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
          <Show when={p.jam && !p.jam.joined}>
            <Dynamic
              component={slot("Button")}
              variant="primary"
              disabled={busy()}
              onClick={() => {
                const jam = p.jam;
                if (jam) void run(() => ipc.jamJoin(jam.id), t("jam.joined"));
              }}
            >
              {t("friends.joinTheirJam")}
            </Dynamic>
          </Show>
          <Dynamic component={slot("Button")} disabled={busy()} onClick={() => void blend()}>
            {t("friends.blend")}
          </Dynamic>
        </Show>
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
  const current = () => (jams() ?? []).find((j) => j.joined);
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
  const pending = () => (friends() ?? []).filter((f) => f.status === "incoming");
  // Listening now first, then the rest, then requests waiting for them.
  const others = () =>
    (friends() ?? [])
      .filter((f) => f.status !== "incoming")
      .sort(
        (a, b) =>
          Number(!!b.now_playing) - Number(!!a.now_playing) ||
          Number(a.status === "outgoing") - Number(b.status === "outgoing") ||
          a.name.localeCompare(b.name),
      );
  const jamOf = (friend: Friend) => (jams() ?? []).find((j) => j.host_id === friend.id);
  const nowInJam = (j: JamView) =>
    j.track ? `${j.track.title} · ${artistNames(j.track as Track)}` : t("jam.silent");
  return (
    <>
      <Show when={pending().length > 0}>
        <section data-ui="friends-block">
          <h2 data-ui="section-title">{t("friends.requests", { n: pending().length })}</h2>
          <ul data-ui="friend-grid">
            <For each={pending()}>{(f) => <FriendCard friend={f} onChange={refresh} />}</For>
          </ul>
        </section>
      </Show>

      <section data-ui="jam-hero" data-active={current() ? "" : undefined}>
        <div data-ui="jam-hero-text">
          <h2 data-ui="section-title">{t("jam.title")}</h2>
          <Show when={current()} fallback={<p data-ui="setting-hint">{t("jam.hint")}</p>}>
            {(j) => (
              <p data-ui="jam-now">
                {j().mine ? t("jam.yours") : t("jam.of", { name: j().host_name })}
                {" · "}
                {nowInJam(j())}
              </p>
            )}
          </Show>
        </div>
        <div data-ui="toolbar">
          <Show
            when={joined()}
            fallback={
              <Dynamic
                component={slot("Button")}
                variant="primary"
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
      </section>

      <section data-ui="friends-block">
        <h2 data-ui="section-title">{t("friends.title")}</h2>
        <Show
          when={others().length > 0}
          fallback={
            <Dynamic
              component={slot("EmptyState")}
              title={t("friends.emptyTitle")}
              message={t("friends.emptyMessage")}
            />
          }
        >
          <ul data-ui="friend-grid">
            <For each={others()}>
              {(f) => <FriendCard friend={f} jam={jamOf(f)} onChange={refresh} />}
            </For>
          </ul>
        </Show>
      </section>

      <section data-ui="friends-block">
        <h2 data-ui="section-title">{t("friends.addTitle")}</h2>
        <div data-ui="friend-code-card">
          <div>
            <span data-ui="eyebrow">{t("friends.yourCodeLabel")}</span>
            <strong data-ui="friend-code">{p.code}</strong>
          </div>
          <Dynamic
            component={slot("Button")}
            disabled={p.code === "—"}
            onClick={() => void copy(p.code, t("friends.codeCopied"))}
          >
            {t("friends.copyCode")}
          </Dynamic>
        </div>
        <form
          data-ui="toolbar"
          onSubmit={(e) => {
            e.preventDefault();
            if (code().trim().length >= 6) void add();
          }}
        >
          <input
            data-ui="input"
            type="text"
            spellcheck={false}
            autocomplete="off"
            aria-label={t("friends.code")}
            placeholder={t("friends.codePlaceholder")}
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
        </form>
      </section>

      <Show when={(shared() ?? []).length > 0}>
        <section data-ui="friends-block">
          <h2 data-ui="section-title">{t("friends.shared")}</h2>
          <ul data-ui="friend-grid">
            <For each={shared()}>
              {(pl) => (
                <li data-ui="friend-card">
                  <div data-ui="friend-head">
                    <Avatar name={pl.owner_name} />
                    <div data-ui="friend-main">
                      <span data-ui="friend-name">{pl.name}</span>
                      <span data-ui="friend-sub">
                        {t("friends.sharedBy", { name: pl.owner_name, n: pl.track_count })}
                      </span>
                    </div>
                  </div>
                  <div data-ui="friend-actions">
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
                  </div>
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
