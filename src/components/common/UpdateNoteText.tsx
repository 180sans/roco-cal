import { Fragment, type ReactNode } from "react";

// 更新公告支持的简单强调标记：<red>...</red> 或 [red]...[/red] 标红，**...** 加粗。
const EMPHASIS_PATTERN = /<red>([\s\S]*?)<\/red>|\[red\]([\s\S]*?)\[\/red\]|\*\*([\s\S]*?)\*\*/gi;

function renderEmphasis(text: string, keyPrefix: string): ReactNode[] {
  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  for (const match of text.matchAll(new RegExp(EMPHASIS_PATTERN.source, EMPHASIS_PATTERN.flags))) {
    const index = match.index ?? 0;
    if (index > lastIndex) nodes.push(text.slice(lastIndex, index));
    const key = `${keyPrefix}-${index}`;
    if (match[1] !== undefined || match[2] !== undefined) {
      nodes.push(<span key={key} className="update-note-red">{renderEmphasis(match[1] ?? match[2] ?? "", key)}</span>);
    } else {
      nodes.push(<strong key={key}>{renderEmphasis(match[3] ?? "", key)}</strong>);
    }
    lastIndex = index + match[0].length;
  }
  if (lastIndex < text.length) nodes.push(text.slice(lastIndex));
  return nodes;
}

function UpdateNoteText({ text }: { text: string }) {
  return <Fragment>{renderEmphasis(text, "update-note")}</Fragment>;
}

export { UpdateNoteText };
