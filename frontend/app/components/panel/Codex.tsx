import { useState } from "react"
import { FiChevronRight } from "react-icons/fi"
import type { Item, Table } from "@myte/shared/types/core"
import Panel from "~/components/container/Panel"
import ExpandableText from "./ExpandableText"

type ItemRow = Table<Item>[number]

type ItemsProps = {
    items: ItemRow[];
};

export default function Codex({items}: ItemsProps) {
    const [open, setOpen] = useState(true)

    return (
        <Panel
            title="Items Codex"
            icon="/icons/codex.svg"
            className="flex-none overflow-hidden rounded-2xl border-2 border-border-panel bg-transparent"
            attribute={
                <p className="bg-[#d9f0d6] text-[#314534] min-w-12 rounded-xl px-3 py-1 text-center text-sm">{items.length}</p>
            }
            action={
                <button
                    type="button"
                    onClick={() => setOpen((value) => !value)}
                    aria-label={`${open ? "Collapse" : "Expand"} item codex`}
                    aria-expanded={open}
                >
                    <FiChevronRight
                        aria-hidden="true"
                        size={24}
                        className={`text-border-panel transition-transform duration-200 cursor-pointer ${open ? "rotate-90" : ""}`}
                    />
                </button>
            }
        >
            <div
                className={`grid transition-[grid-template-rows] duration-200 ease-in-out ${
                    open ? "grid-rows-[1fr]" : "grid-rows-[0fr]"
                }`}
                >
                <div className="min-h-0 overflow-hidden">
                    {items.map((item) => (
                        <div key={item.id} className="ml-8 my-1">
                            <div className="">{item.name.base}</div>
                            <div className="text-xs text-white ml-4">
                                <ExpandableText>
                                    <>
                                        {item.visual && <p><span className="underline color-border-panel">Visual:</span> {item.visual}</p>}
                                        {item.use_cases && <p className="my-0.5"><span className="underline">Use cases:</span> {item.use_cases}</p>}
                                        {item.physical && <p><span className="underline">Physical:</span> {item.physical}</p>}
                                    </>
                                </ExpandableText>
                            </div>
                        </div>
                    )
                    )}
                </div>
            </div>
        </Panel>

    )
}