import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { commands, type Card } from "@/bindings";
import { CARD_BUTTONS, cardText, S } from "@/aesplin/strings";

/** The card beside the floating microphone. What it says and what its button
 * does are decided in card.rs. */
export const FloatingCard: React.FC = () => {
  const [card, setCard] = useState<Card | null>(null);
  const element = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const load = () => commands.currentCard().then(setCard);
    // Listen first, so that no change is missed.
    const unlisten = listen("card-changed", load);
    unlisten.then(load);
    return () => {
      unlisten.then((u) => u());
    };
  }, []);

  // The window takes the card's height, and only then is shown.
  useLayoutEffect(() => {
    if (element.current) commands.placeCard(element.current.offsetHeight);
  }, [card]);

  const text = card && cardText(card.text);
  if (!text) return null;
  const { button } = card;

  return (
    <div className="fc" ref={element} role="alert">
      <h1>{text.title}</h1>
      <p>{text.sentence}</p>
      <div className="fc-buttons">
        {button && (
          <button
            type="button"
            className="fc-main"
            onClick={() => commands.pressCardButton(button)}
          >
            {CARD_BUTTONS[button]}
          </button>
        )}
        <button type="button" onClick={() => commands.dismissCard()}>
          {S.card.dismiss}
        </button>
      </div>
    </div>
  );
};
