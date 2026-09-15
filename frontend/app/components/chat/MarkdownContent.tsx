import { Streamdown, type AnimateOptions } from "streamdown";
import "streamdown/styles.css";

// Hoisted to a constant: Streamdown's memo compares `animated` by reference, so an inline
// object would force every MarkdownContent to re-render on each token.
const ANIMATION: AnimateOptions = { animation: "fadeIn", sep: "word", duration: 120, stagger: 8 }

/**
 * Render a `string` as markdown using `Streamdown` with a custom config.
 */
export default function MarkdownContent({ children, isStreaming }: { children: string, isStreaming?: boolean }) {
  return <Streamdown
    plugins={{}}
    controls={false}
    animated={ANIMATION}
    isAnimating={isStreaming}
  >
    {children}
  </Streamdown>
}
