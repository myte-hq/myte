import { useState, type ReactNode } from "react"

type Props = {
  children: ReactNode
}

export default function ExpandableText ({ children}: Props) {
    const [expanded, setExpanded] = useState(false)

    return (
        <div>
            <div className={expanded ? "" : "line-clamp-2"}>{children}</div>
            <button
                type="button"
                aria-expanded={expanded}
                onClick={() => setExpanded((value) => !value)}
                className="text-border-panel cursor-pointer underline text-sm"
            >
                {expanded ? "Read less" : "Read more"}
            </button>
        </div>
    )
}