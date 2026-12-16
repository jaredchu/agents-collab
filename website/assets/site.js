// Progressive enhancement only: adds copy buttons to code blocks.
// Pages are complete without this script.
(function () {
  "use strict";
  if (!navigator.clipboard || !window.isSecureContext) return;

  var status = document.createElement("p");
  status.className = "visually-hidden";
  status.setAttribute("role", "status");
  status.setAttribute("aria-live", "polite");
  document.body.appendChild(status);
  var latestStatusId = 0;

  var blocks = document.querySelectorAll(".code-block");
  Array.prototype.forEach.call(blocks, function (block) {
    var code = block.querySelector("pre code");
    if (!code) return;
    var labelEl = block.querySelector(".code-label");
    var label = (labelEl && labelEl.textContent ? labelEl.textContent.trim() : "") || "code";
    var button = document.createElement("button");
    var resetTimer = null;
    var requestId = 0;
    button.type = "button";
    button.className = "copy-button";
    button.textContent = "Copy";
    button.setAttribute("aria-label", "Copy " + label);
    button.addEventListener("click", function () {
      requestId += 1;
      var currentRequest = requestId;
      latestStatusId += 1;
      var currentStatus = latestStatusId;
      navigator.clipboard.writeText(code.textContent).then(function () {
        if (currentRequest !== requestId) return;
        button.textContent = "Copied";
        if (currentStatus === latestStatusId) status.textContent = "Copied " + label + " to the clipboard.";
        if (resetTimer !== null) {
          window.clearTimeout(resetTimer);
        }
        resetTimer = window.setTimeout(function () {
          resetTimer = null;
          button.textContent = "Copy";
        }, 2000);
      }, function () {
        if (currentRequest !== requestId) return;
        if (resetTimer !== null) {
          window.clearTimeout(resetTimer);
          resetTimer = null;
        }
        button.textContent = "Copy";
        if (currentStatus === latestStatusId) status.textContent = "Copy failed. Select the text and copy it manually.";
      });
    });
    block.appendChild(button);
  });
})();
