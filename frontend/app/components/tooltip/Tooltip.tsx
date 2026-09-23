import { useState } from "react";

type BaseTooltipProps = {
  children?: React.ReactNode;
  position: "top" | "bottom" | "left" | "right";
};

export type AdditionalInfo = {
  text: string;
  variant: "normal" | "burn" | "poison" | "cold";
};

export type Requirement = {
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

  const variantClasses = {
  normal: "text-black",
  burn: "text-[#E05937]",
  poison: "text-[#70a330]",
  cold: "text-[#1BBFDC]",
};

export default function Tooltip(props: TooltipProps) {

    const [isVisible, setIsVisible] = useState(false);

    const [position, setPosition] = useState({ x: 0, y: 0 });

    

    return (
        <span 
            onMouseEnter={() => setIsVisible(true)} 
            onMouseLeave={() => setIsVisible(false)}
            onMouseMove={(e) =>
                setPosition({
                x: e.clientX,
                y: e.clientY,
                })
            }
        > 
            {props.children}

            {isVisible && (
                <div 
                    className="fixed z-50"
                    /* style={{
                    left: position.x + 24,
                    top: position.y + 24,
                    }} */
                    style={{
                        left: props.position === "right"
                            ? position.x + 18
                            : position.x - 192,
                        top: props.position === "top"
                            ? position.y - 18
                            : position.y + 18,
                    }}
                >
                    {/* Tooltip til items med kun navn og description */}
                    {props.variant === "description" &&(
                        <>
                            { props.description && (
                                <section className="border border-black rounded-md shadow-inner w-48 max-h-max tooltip__bg">
                                    <div className="flex flex-col gap-1 p-4 text-[#18262B] text-sm">
                                            <h3 className="text-base">{props.title}</h3>
                                            <div className="border-2 border-border-secondary"/>
                                            <p className="text-transcript italic">{props.description}</p>
                                        </div>
                                </section>
                            )}
                        </>
                    )}
                    {/* tooltip til våben og ting med flere stats */}
                    {props.variant === "item" && (
                        <section className="border border-black rounded-md shadow-inner w-48 max-h-max tooltip__bg">
                            <div className="flex flex-col gap-1 p-4 text-[#18262B] text-sm">
                                    <h3 className="text-base">{props.title}</h3>
                                    <div className="border-2 border-border-secondary"/>
                                    <p className="text-[#38515F]">{props.type}</p>
                                    <p>
                                        <span className="font-bold">Damage: </span>{props.damage}
                                    </p>
                                    <p>
                                        <span className="font-bold">Range: </span>{props.range}
                                    </p>
                                    <div>
                                        <p className="font-bold">Additional info:</p>
                                        {props.additionalInfo?.map((info) => (
                                            <p key={info.text} className={` ml-2 ${variantClasses[info.variant]}`}>{info.text}</p>
                                        ))}
                                    </div>
                                    <div>
                                        <p className="font-bold">Requires:</p>
                                        {props.requires?.map((requirement) => (
                                            <p className="ml-2" key={requirement.title}>
                                                {requirement.title}:{" "}
                                                <span className={`font-bold ${requirement.completed ? "text-[#385F39]" : "text-error"}`}>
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
                                    <section className="bg-border-secondary border border-black rounded-md shadow-inner w-48 max-h-max">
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