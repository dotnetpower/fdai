/** Entry shim for FDAI PPTX Studio SPA modular frontend. */
import "./js/app.js";
import { initCanvasCommentPins } from "./js/canvas-comment-pins.js";
import { initCanvasProInteractions } from "./js/canvas-pro-interactions.js";
import { initDeckProViews } from "./js/deck-pro-views.js";
import { initDesignIntelModal } from "./js/design-intel-modal.js";
import { initPresenterPro } from "./js/presenter-pro.js";
import { initStudioProModals } from "./js/studio-pro-modals.js";

initCanvasProInteractions();
initCanvasCommentPins();
initDeckProViews();
initPresenterPro();
initStudioProModals();
initDesignIntelModal();
