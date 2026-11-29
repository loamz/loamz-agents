import { useEffect, useRef } from "react";

const GROUPS: { name: string; emoji: string[] }[] = [
  { name: "Smileys", emoji: "😀 😃 😄 😁 😆 😅 🤣 😂 🙂 🙃 😉 😊 😇 🥰 😍 🤩 😘 😗 😚 😙 😋 😛 😜 🤪 😝 🤗 🤭 🤔 🤐 😐 😑 😶 🙄 😏 😒 😬 😌 😔 😪 😴 😷 🤒 🤕 🤢 🤧 🥵 🥶 😵 🤯 🥳 😎 🤓 😕 😟 🙁 😮 😲 😳 🥺 😦 😧 😨 😰 😥 😢 😭 😱 😖 😣 😞 😓 😩 😫 🥱 😤 😡 😠".split(" ") },
  { name: "People", emoji: "👍 👎 👌 ✌️ 🤞 🤟 🤘 🤙 👈 👉 👆 👇 ☝️ ✋ 🤚 🖐 🖖 👋 🤝 🙏 💪 👏 🙌 👐 🤲 ✍️ 🤳 💅 👀 👁 🧠 🗣 👤 👥 🙋 🙆 🙅 🤷 🤦 💁 🙇 🧑‍💻 👨‍💼 👩‍💼 👨‍🍳 👩‍🎓".split(" ") },
  { name: "Hearts and symbols", emoji: "❤️ 🧡 💛 💚 💙 💜 🖤 🤍 💔 ❣️ 💕 💞 💓 💗 💖 💘 💝 ✨ ⭐ 🌟 💫 🔥 💥 💯 ✅ ❌ ❓ ❗ ⚠️ 🎉 🎊 🎁 🏆 🥇".split(" ") },
  { name: "Things", emoji: "☕ 🍵 🍕 🍔 🍟 🌮 🍜 🍚 🍰 🎂 🍎 🍌 🍇 🍉 🥭 🌶 🍺 🥂 🏠 🚗 ✈️ 🚆 🚲 🏖 🌅 🌧 ☀️ 🌙 ⚽ 🏏 🎮 🎧 🎬 📷 📱 💻 📚 📝 📅 💡 💰 🔑 ⏰ 📞".split(" ") },
];

/** A small panel of everyday emoji. Picking one inserts it where the cursor is; Esc or a click outside closes it. */
export function EmojiPicker({ onPick, onClose }: { onPick: (emoji: string) => void; onClose: () => void }) {
  const panel = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const away = (e: PointerEvent) => {
      const target = e.target as Node;
      // The button that opens the panel toggles it itself.
      if (!panel.current?.contains(target) && !(target as HTMLElement).closest?.("[data-emoji-toggle]")) onClose();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    document.addEventListener("pointerdown", away);
    document.addEventListener("keydown", key, true);
    return () => {
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("keydown", key, true);
    };
  }, [onClose]);

  return (
    <div className="emoji" ref={panel} role="dialog" aria-label="Emoji">
      {GROUPS.map((g) => (
        <section key={g.name}>
          <h3>{g.name}</h3>
          <div className="emoji-grid">
            {g.emoji.map((e) => (
              <button key={e} type="button" onClick={() => onPick(e)} aria-label={e}>{e}</button>
            ))}
          </div>
        </section>
      ))}
    </div>
  );
}
