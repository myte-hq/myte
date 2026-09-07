import { Streamdown } from "streamdown";

/**
 * Render a `string` as markdown using `Streamdown` with a custom config.
 */
export default function MarkdownContent({ children }: { children: string }) {
  return <Streamdown
    plugins={{}}
    controls={false}
  >
    {children}
  </Streamdown>
}
