/** Keynote-grade slide transitions (Fade + Morph via mc:AlternateContent) and Fade+Glide micro-animations. */

/**
 * Emit slide transition XML. Morph uses mc:AlternateContent with Fade fallback for older PowerPoint.
 * @param {"none" | "fade" | "morph" | { type: string, speed?: "slow" | "med" | "fast" }} transition
 */
export function transitionXml(transition) {
  if (!transition || transition === "none") return "";
  const spec = typeof transition === "string" ? { type: transition } : transition;
  const spd = spec.speed ?? "med";

  if (spec.type === "morph") {
    return `<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:p159="http://schemas.microsoft.com/office/powerpoint/2015/09/main">
      <mc:Choice Requires="p159">
        <p:transition spd="${spd}"><p159:morph option="byObject"/></p:transition>
      </mc:Choice>
      <mc:Fallback>
        <p:transition spd="${spd}"><p:fade/></p:transition>
      </mc:Fallback>
    </mc:AlternateContent>`;
  }

  if (spec.type === "fade") {
    return `<p:transition spd="${spd}"><p:fade/></p:transition>`;
  }

  return "";
}

/**
 * Emit subtle Keynote entrance micro-animations (auto-triggered on slide begin).
 * Supports "fade-glide" (Fade + decelerating upward glide), "fade", and "zoom-in".
 * Items with preset === "none" are skipped.
 * @param {Array<{ spid: number, preset?: string, delayMs?: number, durMs?: number }>} animItems
 */
export function timingXml(animItems) {
  const activeItems = (animItems ?? []).filter((item) => item && item.preset !== "none");
  if (activeItems.length === 0) return "";

  let nextTnId = 5;
  const effectNodes = [];

  for (const item of activeItems) {
    const preset = item.preset ?? "fade-glide";
    const delay = Math.max(0, Math.round(item.delayMs ?? 120));
    const fadeDur = Math.max(150, Math.round(item.durMs ?? 450));
    const glideDur = Math.max(200, Math.round((item.durMs ?? 450) + 180));
    const spid = item.spid;

    // 1) Fade entrance (presetID=10, entr)
    const fadeParId = nextTnId++;
    const setId = nextTnId++;
    const animEffId = nextTnId++;

    effectNodes.push(`<p:par>
      <p:cTn id="${fadeParId}" presetID="10" presetClass="entr" presetSubtype="0" fill="hold" grpId="0" nodeType="withEffect">
        <p:stCondLst><p:cond delay="${delay}"/></p:stCondLst>
        <p:childTnLst>
          <p:set>
            <p:cBhvr>
              <p:cTn id="${setId}" dur="1" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn>
              <p:tgtEl><p:spTgt spid="${spid}"/></p:tgtEl>
              <p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst>
            </p:cBhvr>
            <p:to><p:strVal val="visible"/></p:to>
          </p:set>
          <p:animEffect transition="in" filter="fade">
            <p:cBhvr>
              <p:cTn id="${animEffId}" dur="${fadeDur}"/>
              <p:tgtEl><p:spTgt spid="${spid}"/></p:tgtEl>
            </p:cBhvr>
          </p:animEffect>
        </p:childTnLst>
      </p:cTn>
    </p:par>`);

    // 2) Subtle decelerated upward glide (presetID=42, path)
    if (preset === "fade-glide") {
      const pathParId = nextTnId++;
      const motionId = nextTnId++;
      effectNodes.push(`<p:par>
        <p:cTn id="${pathParId}" presetID="42" presetClass="path" presetSubtype="0" decel="100000" fill="hold" grpId="1" nodeType="withEffect">
          <p:stCondLst><p:cond delay="${delay}"/></p:stCondLst>
          <p:childTnLst>
            <p:animMotion origin="layout" path="M 0 0.018 L 0 0 " pathEditMode="relative" rAng="0" ptsTypes="AA">
              <p:cBhvr>
                <p:cTn id="${motionId}" dur="${glideDur}" fill="hold"/>
                <p:tgtEl><p:spTgt spid="${spid}"/></p:tgtEl>
                <p:attrNameLst><p:attrName>ppt_x</p:attrName><p:attrName>ppt_y</p:attrName></p:attrNameLst>
              </p:cBhvr>
              <p:rCtr x="0" y="900"/>
            </p:animMotion>
          </p:childTnLst>
        </p:cTn>
      </p:par>`);
    } else if (preset === "zoom-in") {
      const scaleParId = nextTnId++;
      const scaleId = nextTnId++;
      effectNodes.push(`<p:par>
        <p:cTn id="${scaleParId}" presetID="23" presetClass="entr" presetSubtype="0" decel="100000" fill="hold" grpId="1" nodeType="withEffect">
          <p:stCondLst><p:cond delay="${delay}"/></p:stCondLst>
          <p:childTnLst>
            <p:animScale>
              <p:cBhvr>
                <p:cTn id="${scaleId}" dur="${fadeDur}" fill="hold"/>
                <p:tgtEl><p:spTgt spid="${spid}"/></p:tgtEl>
              </p:cBhvr>
              <p:from x="94000" y="94000"/>
              <p:to x="100000" y="100000"/>
            </p:animScale>
          </p:childTnLst>
        </p:cTn>
      </p:par>`);
    } else if (preset === "pulse" || preset === "highlight") {
      const emphParId = nextTnId++;
      const scaleId = nextTnId++;
      const nodeType = item.trigger === "onClick" ? "clickEffect" : "withEffect";
      effectNodes.push(`<p:par>
        <p:cTn id="${emphParId}" presetID="26" presetClass="emph" presetSubtype="0" fill="hold" grpId="2" nodeType="${nodeType}">
          <p:stCondLst><p:cond delay="${delay}"/></p:stCondLst>
          <p:childTnLst>
            <p:animScale autoRev="1">
              <p:cBhvr>
                <p:cTn id="${scaleId}" dur="${fadeDur}" fill="hold"/>
                <p:tgtEl><p:spTgt spid="${spid}"/></p:tgtEl>
              </p:cBhvr>
              <p:by x="106000" y="106000"/>
            </p:animScale>
          </p:childTnLst>
        </p:cTn>
      </p:par>`);
    } else if (preset === "fade-out") {
      const exitParId = nextTnId++;
      const exitEffId = nextTnId++;
      const nodeType = item.trigger === "onClick" ? "clickEffect" : "afterEffect";
      effectNodes.push(`<p:par>
        <p:cTn id="${exitParId}" presetID="10" presetClass="exit" presetSubtype="0" fill="hold" grpId="3" nodeType="${nodeType}">
          <p:stCondLst><p:cond delay="${delay}"/></p:stCondLst>
          <p:childTnLst>
            <p:animEffect transition="out" filter="fade">
              <p:cBhvr>
                <p:cTn id="${exitEffId}" dur="${fadeDur}"/>
                <p:tgtEl><p:spTgt spid="${spid}"/></p:tgtEl>
              </p:cBhvr>
            </p:animEffect>
          </p:childTnLst>
        </p:cTn>
      </p:par>`);
    } else if (preset === "path" && item.path) {
      const pathParId = nextTnId++;
      const motionId = nextTnId++;
      const nodeType = item.trigger === "onClick" ? "clickEffect" : "withEffect";
      effectNodes.push(`<p:par>
        <p:cTn id="${pathParId}" presetID="42" presetClass="path" presetSubtype="0" decel="100000" fill="hold" grpId="4" nodeType="${nodeType}">
          <p:stCondLst><p:cond delay="${delay}"/></p:stCondLst>
          <p:childTnLst>
            <p:animMotion origin="layout" path="${String(item.path).replace(/"/g, "")}" pathEditMode="relative" rAng="0" ptsTypes="AA">
              <p:cBhvr>
                <p:cTn id="${motionId}" dur="${glideDur}" fill="hold"/>
                <p:tgtEl><p:spTgt spid="${spid}"/></p:tgtEl>
                <p:attrNameLst><p:attrName>ppt_x</p:attrName><p:attrName>ppt_y</p:attrName></p:attrNameLst>
              </p:cBhvr>
            </p:animMotion>
          </p:childTnLst>
        </p:cTn>
      </p:par>`);
    }
  }

  return `<p:timing>
    <p:tnLst>
      <p:par>
        <p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot">
          <p:childTnLst>
            <p:seq concurrent="1" nextAc="seek">
              <p:cTn id="2" dur="indefinite" nodeType="mainSeq">
                <p:childTnLst>
                  <p:par>
                    <p:cTn id="3" fill="hold">
                      <p:stCondLst>
                        <p:cond delay="indefinite"/>
                        <p:cond evt="onBegin" delay="0"><p:tn val="2"/></p:cond>
                      </p:stCondLst>
                      <p:childTnLst>
                        <p:par>
                          <p:cTn id="4" fill="hold">
                            <p:stCondLst><p:cond delay="0"/></p:stCondLst>
                            <p:childTnLst>
                              ${effectNodes.join("\n")}
                            </p:childTnLst>
                          </p:cTn>
                        </p:par>
                      </p:childTnLst>
                    </p:cTn>
                  </p:par>
                </p:childTnLst>
              </p:cTn>
              <p:prevCondLst><p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst>
              <p:nextCondLst><p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst>
            </p:seq>
          </p:childTnLst>
        </p:cTn>
      </p:par>
    </p:tnLst>
  </p:timing>`;
}
