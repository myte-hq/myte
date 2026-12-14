import { useState } from "react"
import { FiChevronRight } from "react-icons/fi"
import type { HouseRule, Table } from "@myte/shared/types/core"
import Panel from "~/components/container/Panel"
import ExpandableText from "./ExpandableText"

type HouseRuleRow = Table<HouseRule>[number]

type HouseRulesProps = {
    houseRules: HouseRuleRow[];
};

export default function Rules({houseRules}: HouseRulesProps) {
    const [open, setOpen] = useState(true)

    return (
        <Panel
            title="House Rules"
            icon="/icons/rules.svg"
            className="flex-none overflow-hidden rounded-2xl border-2 border-border-panel bg-transparent"
            action={
                <button
                    type="button"
                    onClick={() => setOpen((value) => !value)}
                    aria-label={`${open ? "Collapse" : "Expand"} house rules`}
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
                    {houseRules.map((rule) => (
                        <div key={rule.id} className="ml-8 my-1">
                            <div>{rule.name.base}</div>
                            <div className="text-xs text-white ml-4">
                                <ExpandableText>
                                    {rule.instructions && <p>{rule.instructions}</p>}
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