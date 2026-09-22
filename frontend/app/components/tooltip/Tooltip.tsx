import { useState } from "react";

type BaseTooltipProps = {
  children?: React.ReactNode;
  position: "top" | "bottom" | "left" | "right";
};

type AdditionalInfo = {
  text: string;
  variant: "normal" | "burn" | "poison";
};

type Requirement = {
    title: string;
    value: number
    completed: boolean;
}

type ItemTooltipProps = BaseTooltipProps & {
  variant: "item";
  title: string;
  type?: string;
  damage?: string;
  range?: string;
  additionalInfo?: AdditionalInfo[];
  requires?: Requirement[];
  description: string;
};

type DescriptionTooltipProps = BaseTooltipProps & {
  variant: "description";
  title: string;
  description?: string;
};

type InfoTooltipProps = BaseTooltipProps & {
  variant: "info";
  description?  : string;
};

type TooltipProps =
  | ItemTooltipProps
  | DescriptionTooltipProps
  | InfoTooltipProps;

export default function Tooltip(props: TooltipProps) {

    const [isVisible, setIsVisible] = useState(false);

    const [position, setPosition] = useState({ x: 0, y: 0 });

    

    return (
        <span 
            onMouseEnter={() => setIsVisible(true)} 
            onMouseLeave={() => setIsVisible(false)}
            onMouseMove={(e) =>
                setPosition({
                x: e.clientX + 12,
                y: e.clientY + 12,
                })
            }
        > 
            {props.children}

            {isVisible && (
                <div 
                    className="fixed z-50"
                    style={{
                    left: position.x + 12,
                    top: position.y + 12,
                    }}
                    /* style={{
                        left: props.position === "right"
                            ? position.x + 12
                            : position.x - 12,
                        top: props.position === "top"
                            ? position.y - 12
                            : position.y + 12,
                    }} */
                >
                    {/* Tooltip til items med kun navn og description */}
                    {props.variant === "description" &&(
                        <>
                            { props.description && (
                                <section className="border shadow-inner w-48 max-h-max tooltip__bg">
                                    <div className="p-4 text-[#18262B] text-sm">
                                            <h3 className="text-base">{props.title}</h3>
                                            <p className="text-transcript italic">{props.description}</p>
                                        </div>
                                </section>
                            )}
                        </>
                    )}
                    {/* tooltip til våben og ting med flere stats */}
                    {props.variant === "item" && (
                        <section className="border shadow-inner w-48 max-h-max tooltip__bg">
                            <div className="p-4 text-[#18262B] text-sm">
                                    <h3 className="text-base">{props.title}</h3>
                                    <p className="text-[#38515F]">{props.type}</p>
                                    <p>
                                        <span className="bold">Damage: </span>{props.damage}
                                    </p>
                                    <p>
                                        <span className="bold">Range: </span>{props.range}
                                    </p>
                                    <div>
                                        <p className="bold">Additional info:</p>
                                        {props.additionalInfo?.map((info) => (
                                            <p className={info.variant} key={info.text}>{info.text}</p>
                                        ))}
                                    </div>
                                    <div>
                                        <p className="bold">Requires:</p>
                                        {props.requires?.map((requirement) => (
                                            <p key={requirement.title}>
                                                {requirement.title}:{" "}
                                                <span className={requirement.completed ? "text-[#385F39]" : "text-error"}>
                                                    {requirement.value}
                                                </span>
                                            </p>
                                        ))}
                                    </div>
                                    <p className="text-xs text-[#38515F] italic">{props.description}</p>
                                </div>
                        </section>
                    )}

                    {/* tooltip til kategorier */}
                    {props.variant === "info" && (
                            <>
                                { props.description && (
                                    <section className="bg-border-secondary border shadow-inner w-48 max-h-max">
                                        <div className="p-4 text-foreground">
                                            <p className="text-sm">{props.description}</p>
                                        </div>
                                    </section>
                                )}
                            </>
                        ) 
                    }
                </div>
            )}
        </span>
    )
}