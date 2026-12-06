// MediaPipe exposes its hand landmarker to browsers as a JavaScript module.
const sessions = new WeakMap();

export function stopHandTracking(video) {
    const session = sessions.get(video);
    if (!session) return;
    sessions.delete(video);
    cancelAnimationFrame(session.frame);
    session.stream?.getTracks().forEach(track => track.stop());
    session.tracker?.close();
    video.pause();
    video.srcObject = null;
}

export async function startHandTracking(video, onFrame, onError) {
    stopHandTracking(video);
    const session = {};
    sessions.set(video, session);
    const active = () => sessions.get(video) === session;
    try {
        const stream = await navigator.mediaDevices.getUserMedia({
            video: { facingMode: "user" }, audio: false,
        });
        if (!active()) {
            stream.getTracks().forEach(track => track.stop());
            return false;
        }
        session.stream = stream;
        video.srcObject = stream;
        await video.play();

        const base = new URL("upstream/", document.baseURI);
        const { FilesetResolver, HandLandmarker } = await import(new URL("assets/vision_bundle-Cn77874a.js", base));
        const files = await FilesetResolver.forVisionTasks(new URL("mediapipe/wasm", base).href);
        if (!active()) return false;

        const tracker = await HandLandmarker.createFromOptions(files, {
            baseOptions: { modelAssetPath: new URL("mediapipe/hand_landmarker.task", base).href },
            runningMode: "VIDEO",
            numHands: 2,
        });
        if (!active()) {
            tracker.close();
            return false;
        }
        session.tracker = tracker;
        let lastTime = -1;
        const frame = timestamp => {
            if (!active()) return;
            try {
                if (video.readyState >= 2 && video.currentTime !== lastTime) {
                    lastTime = video.currentTime;
                    const hands = tracker.detectForVideo(video, timestamp).landmarks;
                    const coordinates = new Float32Array(hands.length * 63);
                    let offset = 0;
                    for (const hand of hands) {
                        for (const point of hand) {
                            coordinates[offset++] = 1 - point.x;
                            coordinates[offset++] = point.y;
                            coordinates[offset++] = point.z;
                        }
                    }
                    onFrame(coordinates, timestamp, video.videoHeight / Math.max(video.videoWidth, 1));
                }
                session.frame = requestAnimationFrame(frame);
            } catch (error) {
                stopHandTracking(video);
                onError(String(error));
            }
        };
        session.frame = requestAnimationFrame(frame);
        return true;
    } catch (error) {
        if (!active()) return false;
        stopHandTracking(video);
        throw error;
    }
}
