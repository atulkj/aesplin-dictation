import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { commands, type Card, type Check } from "@/bindings";
import { CARD_BUTTONS, cardText, S } from "@/aesplin/strings";

/** Without the brackets that MedASR writes around a heading. */
const plain = (words: string) => words.replace(/[[\]]/g, "");

/** A place to check: what the text has in bold, then the other version. */
const CheckRow: React.FC<Check> = ({ place, changed }) => {
  const { before, after } = place;
  const typed = plain(place.typed);
  const heard = plain(place.heard);
  let other = S.secondTypist.heard(heard);
  if (changed) other = S.secondTypist.wrote(typed);
  else if (!heard) other = S.secondTypist.heardNothing;
  else if (!typed) other = S.secondTypist.alsoHeard(heard);
  return (
    <li>
      {before} <b>{(changed ? heard : typed) || "[…]"}</b> {after}
      <small>{other}</small>
    </li>
  );
};

/** The card beside the floating microphone. What it says and what its button
 * does are decided in card.rs. */
export const FloatingCard: React.FC = () => {
  const [card, setCard] = useState<Card | null>(null);
  const [checks, setChecks] = useState<Check[]>([]);
  const element = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const load = async () => {
      const card = await commands.currentCard();
      const lists = card?.text === "CheckWords";
      setChecks(lists ? await commands.wordsToCheck() : []);
      setCard(card);
    };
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
      {checks.length > 0 && (
        <ul>
          {checks.map((check, i) => (
            <CheckRow key={i} {...check} />
          ))}
        </ul>
      )}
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
