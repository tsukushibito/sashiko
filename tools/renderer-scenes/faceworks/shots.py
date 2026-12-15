"""Fixed reference views. World coordinates in metres, angles in radians."""
from math import sin, cos, radians


def conditions():
    for model, center, ear, height in [
        ("ira", (0, .055, .030), (.086, .05, -.039), .255),
        ("lee", (0, -.022, -.021), (.083, -.023, -.078), .271),
    ]:
        for view, angle, target, span in [
            ("front", 0, center, height),
            ("quarter", 45, center, height),
            ("profile", 90, (0, center[1], center[2] - .039), height),
            ("ear", 78, ear, .096),
            ("talk", 0, center, .56),
            ("eye", 0, (.0344, .073, .063), .035),
            ("eye-angle", 38, (.0344, .073, .063), .035),
        ]:
            if model == "lee" and view.startswith("eye"):
                continue
            yaw = radians(angle)
            eye = [target[0] + sin(yaw)*span*2, target[1], target[2] + cos(yaw)*span*2]
            for name, light in [
                ("key", [0.7, .4, 1]),
                ("side", [1.48, .12, 1]),
                ("rim", [-2.27, .19, 1.6]),
                ("sky", [0.7, .4, 0]),
            ]:
                yield dict(name=f"{model}-{view}-{name}", model=model, eye=eye,
                           target=target, fov=.5, light=light)
